//! Image-backed settings restore and write requests.
//! `Settings::restore_ready` merges the verified boot image through
//! `Controller::restore_untouched` in `mcu/crates/purifier-core/src/controller.rs`.
//! The polled adapter in `../runtime/cooperative/settings.rs` checks the same
//! ownership per record. `Settings::observe` tracks submitted requests.
//! `eeprom::writer` owns EEPROM confirmation.
mod calibration;
mod records;

use super::eeprom::{self, LAYOUT, NvState, want_slot};
use crate::{MODEL, runtime::shared_bus::SharedBus};
use embassy_executor::Spawner;
use link_service::eeprom_values::{SPEED_FAVORITE, accepted_speed_rpm};
use purifier::{Appliance, Stats};
use purifier_core::Setting;
use purifier_storage::layout::{
    Auxiliary, Favorite, GAS_SLOTS, Property, Stored, full_records::Cell,
};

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
        // A raw record is reconciled separately, before the wire projection.
        favorite_rpm: match LAYOUT.favorite() {
            Favorite::Level | Favorite::RawRpm => None,
            Favorite::Rpm => app.controller().favorite_rpm().map(|(rpm, _)| rpm),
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
    raw_favorite: Option<u32>,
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
                        .and_then(|rpm| accepted_speed_rpm(u32::from(rpm)))
                        .and_then(|rpm| product.bounded_favorite(rpm));
                    app.controller_mut().set_calibrated_favorite(rpm);
                }
            }
        }
        if LAYOUT.favorite() == Favorite::RawRpm {
            self.raw_favorite = eeprom::record_value(Cell::FAVORITE_SPEED);
        }
        app.link_mut().set_eeprom_values(records::load(image));
        {
            // Only a verified, erased field carries a wire sentinel.
            let extra = &mut app.link_mut().model_state;
            self.favorite_unset = LAYOUT.favorite_erased(image);
            extra.favorite_unset = self.favorite_unset && !favorite_requested;
            let unit = word(Property::TemperatureUnit);
            extra.unit_unset = unit == Some(u32::MAX);
            if let Some(fahrenheit) = records::temperature_unit(LAYOUT, unit) {
                extra.fahrenheit = fahrenheit;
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

    /// Reconcile the raw word once for every wire profile using this layout.
    /// The controller's final choice is authoritative for presets. A legacy
    /// custom write carries the nominal value separately from the safe demand.
    fn observe_raw_favorite(&mut self, app: &mut Appliance) {
        let ctl = app.controller();
        let live = ctl.favorite_rpm();
        let chosen = !ctl.untouched(Setting::Favorite);
        let wire_raw = app
            .link()
            .eeprom_values()
            .map(|values| values.favorite_rpm());
        let next = match live {
            Some((rpm, true)) if chosen => Some(u32::from(rpm)),
            _ if wire_raw.is_some() && wire_raw != self.raw_favorite => {
                wire_raw.filter(|&raw| accepted_speed_rpm(raw).is_some())
            }
            Some((rpm, false)) if chosen => {
                let product = purifier::product(MODEL);
                let stored_raw = wire_raw.filter(|&raw| {
                    accepted_speed_rpm(raw)
                        .and_then(|raw| product.bounded_favorite(raw))
                        .is_some_and(|bounded| bounded.get() == rpm)
                });
                // An unchanged raw word can still be active after another
                // preference has claimed Favorite earlier in this boot.
                Some(stored_raw.unwrap_or(u32::from(rpm)))
            }
            _ => None,
        };
        let Some(raw) = next else {
            return;
        };
        if self.raw_favorite != Some(raw) {
            eeprom::stage_record(Cell::FAVORITE_SPEED, raw);
            self.raw_favorite = Some(raw);
        }
        let link = app.link_mut();
        if let Some(values) = link.eeprom_values_mut() {
            values.speeds[SPEED_FAVORITE] = raw;
        }
        self.favorite_unset = false;
        link.model_state.favorite_unset = false;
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
        if LAYOUT.favorite() == Favorite::RawRpm {
            self.observe_raw_favorite(app);
        }
        let record_changes = records::observe(app.link_mut());
        if let Some(changes) = &record_changes {
            if changes.levels
                && purifier::product(MODEL).speeds.per_unit_calibration
                && let Some(levels) = eeprom::level_speeds()
            {
                calibration::apply_levels(app.controller_mut(), levels);
            }
            if changes.filter_max
                && let Some(hours) = eeprom::filter_max_hours()
            {
                app.set_filter_max(hours);
            }
        }
        let link = app.link_mut();
        let extra = &link.model_state;
        if self.favorite_unset
            && !extra.favorite_unset
            && let Some((slot, value)) = next.favorite_slot(MODEL)
        {
            want_slot(slot, value);
            self.favorite_unset = false;
        }
        let fahrenheit = (!extra.unit_unset).then_some(extra.fahrenheit);
        let country = extra.country;
        if let Some(fahrenheit) = fahrenheit
            && (Some(fahrenheit) != self.fahrenheit
                || record_changes.is_some_and(|changes| changes.temperature_unit))
        {
            let raw = records::encode_temperature_unit(LAYOUT, fahrenheit);
            stage(Property::TemperatureUnit, raw);
            if let Some(values) = link.eeprom_values_mut() {
                values.temp_unit = raw.cast_signed();
            }
            self.fahrenheit = Some(fahrenheit);
        }
        if let Some(code) = country
            && Some(code) != self.country
        {
            stage(Property::Country, code.cast_unsigned());
            if let Some(values) = link.eeprom_values_mut() {
                values.country = code;
            }
            self.country = Some(code);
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
