//! OLED startup settings merge and write requests.
//! `Settings::restore_ready` merges the verified boot image through
//! `Controller::restore_untouched` in `mcu/crates/purifier-core/src/controller.rs`.
//! The polled adapter in `../runtime/segments/settings.rs` checks the same
//! ownership per record. `Settings::observe` tracks submitted requests.
//! `eeprom::writer` owns EEPROM confirmation.
mod calibration;
mod v17;

use super::eeprom::{self, LAYOUT, NvState, want_slot};
use crate::{MODEL, runtime::shared_bus::SharedBus};
use embassy_executor::Spawner;
use purifier::{Appliance, Stats};
use purifier_storage::layout::{Auxiliary, Favorite, GAS_SLOTS, Property, Stored};

const TRACKS_PM25: bool = LAYOUT.slot(Property::Pm25Sum).is_some();

fn requested(app: &Appliance) -> Stored {
    let extra = app.link().model_state;
    Stored {
        settings: app.settings(),
        gestures: extra.gestures,
        plasma: extra.plasma.on,
        plasma_in_sleep: extra.plasma.in_sleep,
        uv: extra.uv,
        ionizer: extra.ionizer,
        // A raw calibration may exceed the active motor limit. Keep it
        // untouched until an explicit choice. If the host exposes the
        // raw word, its adapter owns that write, including the unclamped RPM.
        favorite_rpm: match LAYOUT.favorite() {
            Favorite::Level => None,
            Favorite::RawRpm
                if app.link().eeprom_values().is_some()
                    || app.controller().untouched(purifier_core::Setting::Favorite) =>
            {
                None
            }
            Favorite::Rpm | Favorite::RawRpm => app.controller().favorite_rpm().map(|(rpm, _)| rpm),
        },
    }
}

fn stage(property: Property, value: u32) {
    if let Some(slot) = LAYOUT.slot(property) {
        want_slot(slot, value);
    }
}

#[derive(Default)]
pub(crate) struct Settings {
    defaults: Option<Stored>,
    // Starts at the decoded boot image, then advances on submission.
    last_submitted: Option<Stored>,
    favorite_level: Option<u8>,
    favorite_unset: bool,
    fahrenheit: Option<bool>,
    country: Option<i32>,
    stats: Option<Stats>,
    gas: Option<[u8; 24]>,
}

impl Settings {
    /// Controller preferences track early commands per field. Auxiliary
    /// controls and gas history need their initial state before the first
    /// poll. Motor demand waits for resolution in either case.
    pub(crate) async fn start(
        spawner: Spawner,
        bus: &'static SharedBus,
        app: &mut Appliance,
    ) -> Self {
        let mut store = Self {
            defaults: Some(requested(app)),
            ..Self::default()
        };
        spawner.spawn(eeprom::writer(bus).expect("settings writer"));
        if LAYOUT.auxiliary() != Auxiliary::None || LAYOUT.has_gas_history() {
            eeprom::LOADED.wait().await;
            store.restore_ready(app);
        }
        store
    }

    /// Resolve storage exactly once. An unreadable or foreign image leaves
    /// the stopped defaults and live requests in RAM with writes disabled.
    pub(crate) fn restore_ready(&mut self, app: &mut Appliance) -> bool {
        let Some(defaults) = self.defaults else {
            return true;
        };
        if eeprom::state() == NvState::Pending {
            return false;
        }
        self.defaults = None;
        let image = eeprom::recognised_image();
        self.last_submitted = image.and_then(|bytes| Stored::decode(MODEL, bytes, defaults));
        if eeprom::fault() || (image.is_some() && self.last_submitted.is_none()) {
            app.storage_failed();
        }
        let saved = self.last_submitted.unwrap_or(defaults);
        let favorite_requested = app
            .controller_mut()
            .restore_untouched(super::restorable(saved.settings));
        if let (Some(image), Some(saved)) = (image, self.last_submitted) {
            self.restore_properties(app, image, saved, favorite_requested);
        }
        app.restore(None);
        defmt::info!(
            "nv: settings restored power={} brightness={}",
            app.settings().power,
            app.settings().brightness
        );
        true
    }

    fn restore_properties(
        &mut self,
        app: &mut Appliance,
        image: &[u8],
        saved: Stored,
        favorite_requested: bool,
    ) {
        let word = |property| LAYOUT.read(image, LAYOUT.slot(property)?);
        if LAYOUT.auxiliary() != Auxiliary::None {
            let extra = &mut app.link_mut().model_state;
            extra.gestures = saved.gestures;
            (extra.plasma.on, extra.plasma.in_sleep) = (saved.plasma, saved.plasma_in_sleep);
            extra.uv = saved.uv;
            extra.ionizer = saved.ionizer;
        }
        let product = purifier::product(MODEL);
        if let Some(hours) = eeprom::filter_max_hours() {
            app.set_filter_max(hours);
        }
        if product.speeds.per_unit_calibration
            && let Some(levels) = eeprom::level_speeds()
        {
            calibration::apply_levels(app.controller_mut(), levels);
        }

        // A command accepted during the read owns Favorite even if it
        // repeated the boot default over a previously stored custom RPM.
        if !favorite_requested {
            match LAYOUT.favorite() {
                Favorite::Level => {}
                Favorite::Rpm => {
                    if let Some(rpm) = saved.favorite_rpm {
                        let _ = app
                            .controller_mut()
                            .apply(purifier_core::Request::SetFavoriteRpm(rpm));
                    }
                }
                Favorite::RawRpm => {
                    let rpm = saved
                        .favorite_rpm
                        .and_then(|rpm| {
                            link_service::eeprom_values::accepted_speed_rpm(u32::from(rpm))
                        })
                        .and_then(|rpm| product.bounded_favorite(rpm));
                    app.controller_mut().set_calibrated_favorite(rpm);
                    self.favorite_level = Some(saved.settings.favorite_level);
                }
            }
        }
        if product.wire.dialect == miio_device::profile::Dialect::V17 {
            app.link_mut().set_eeprom_values(v17::load(image));
        }
        {
            // Only a verified, erased field carries a wire sentinel.
            let extra = &mut app.link_mut().model_state;
            self.favorite_unset = LAYOUT.favorite_erased(image);
            extra.favorite_unset = self.favorite_unset && !favorite_requested;
            let unit = word(Property::TemperatureUnit);
            extra.unit_unset = unit == Some(u32::MAX);
            if let Some(unit @ 1..=2) = unit {
                extra.fahrenheit = unit == 2;
            }
            self.fahrenheit = (!extra.unit_unset).then_some(extra.fahrenheit);
            if let Some(code) = word(Property::Country) {
                self.country = Some(code.cast_signed());
                extra.country = self.country;
            }
        }

        if TRACKS_PM25
            && let (Some(volume), Some(pm25_sum), Some(samples)) = (
                word(Property::CleanedAir),
                word(Property::Pm25Sum),
                word(Property::Pm25Samples),
            )
        {
            let stats = Stats {
                volume,
                pm25_sum,
                samples,
                running_s: word(Property::RunningSeconds).unwrap_or_default(),
            };
            self.stats = Some(stats);
            app.restore_stats(stats);
        }
    }

    #[cfg(sgp30)]
    pub(crate) fn gas(&self) -> product_inputs::Gas {
        self.last_submitted
            .and_then(|_| eeprom::recognised_image())
            .and_then(|image| LAYOUT.gas_state(image))
            .and_then(|state| product_inputs::Gas::restore(&state))
            .unwrap_or_default()
    }

    #[cfg(sgp30)]
    pub(crate) fn note_gas(&mut self, history: [u8; 24]) {
        if LAYOUT.has_gas_history() {
            self.gas = Some(history);
        }
    }

    /// Compare with the decoded image on the first pass, including requests
    /// that arrived during startup. Queue only mapped changes after that.
    pub(crate) fn observe(&mut self, app: &mut Appliance) {
        let Some(previous) = self.last_submitted else {
            return;
        };
        let next = requested(app);
        if next != previous {
            next.changes(MODEL, &previous, want_slot);
            self.last_submitted = Some(next);
        }
        if app.link().eeprom_values().is_some() {
            let favorite_level = app
                .controller()
                .favorite_rpm()
                .and_then(|(_, from_level)| from_level.then_some(app.settings().favorite_level));
            if let Some(changes) =
                v17::observe(app.link_mut(), favorite_level, &mut self.favorite_level)
            {
                if changes.levels {
                    calibration::apply_levels(app.controller_mut(), changes.values.level_speeds());
                }
                if changes.filter_max {
                    app.set_filter_max(changes.values.filter_max_h);
                }
            }
        } else {
            let extra = &app.link().model_state;
            if self.favorite_unset
                && !extra.favorite_unset
                && let Some((slot, value)) = next.favorite_slot(MODEL)
            {
                want_slot(slot, value);
                self.favorite_unset = false;
            }
            if !extra.unit_unset && Some(extra.fahrenheit) != self.fahrenheit {
                stage(
                    Property::TemperatureUnit,
                    if extra.fahrenheit { 2 } else { 1 },
                );
                self.fahrenheit = Some(extra.fahrenheit);
            }
            if let Some(code) = extra.country
                && Some(code) != self.country
            {
                stage(Property::Country, code.cast_unsigned());
                self.country = Some(code);
            }
        }
        if TRACKS_PM25
            && let Some(stats) = app.stats()
            && self.stats != Some(stats)
        {
            stage(Property::CleanedAir, stats.volume);
            stage(Property::Pm25Sum, stats.pm25_sum);
            stage(Property::Pm25Samples, stats.samples);
            stage(Property::RunningSeconds, stats.running_s);
            self.stats = Some(stats);
        }
        // Checkpoint the latest gas history at power-off. The codec writes
        // all six words as one page-local record in physical order.
        if LAYOUT.has_gas_history()
            && previous.settings.power
            && !next.settings.power
            && let Some(state) = self.gas.take()
        {
            for (slot, word) in GAS_SLOTS.into_iter().zip(state.as_chunks::<4>().0) {
                want_slot(slot, u32::from_le_bytes(*word));
            }
        }
    }
}
