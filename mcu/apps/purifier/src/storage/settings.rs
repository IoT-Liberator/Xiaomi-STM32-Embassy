//! One settings owner for all OLED boards. The EEPROM worker publishes
//! an immutable boot image. We restore untouched preferences once, keep
//! the decoded values as a baseline and submit only subsequent differences.
//! The baseline is the last request. Only the worker confirms a write.
//! `Controller::untouched` in crates/purifier-core/src/controller.rs decides
//! which fields belong to an early command. Here `restore_untouched` merges
//! the boot settings. In runtime/segments/settings.rs, `can_restore` asks the
//! same question per record before restoring it from purifier-storage/src/segmented.rs.
mod calibration;

use super::eeprom::{self, CALIBRATED, LAYOUT, NvState, want_slot};
use crate::{MODEL, runtime::shared_bus::SharedBus};
use embassy_executor::Spawner;
use purifier::{Appliance, Stats};
use purifier_storage::layout::{GAS_SLOTS, Property, Stored};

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
        // A whole-Hz drive rounds the wire value. Its calibration owns
        // the original RPM so a read alone cannot change it.
        favorite_rpm: if CALIBRATED {
            None
        } else {
            app.controller().favorite_rpm().map(|(rpm, _)| rpm)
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
    baseline: Option<Stored>,
    favorite_level: u8,
    favorite_unset: bool,
    fahrenheit: Option<bool>,
    country: Option<i32>,
    stats: Option<Stats>,
    gas: Option<[u8; 24]>,
}

impl Settings {
    /// A full double read takes about two seconds. Accept commands during
    /// that transfer, keeping motor demand inhibited. Short prefixes supply
    /// the first input poll and, where fitted, the gas sensor's boot state.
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
        if eeprom::PREFIX {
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
        self.baseline = image.and_then(|bytes| Stored::decode(MODEL, bytes, defaults));
        if eeprom::fault() || (image.is_some() && self.baseline.is_none()) {
            app.storage_failed();
        }
        let saved = self.baseline.unwrap_or(defaults);
        let favorite_requested = app
            .controller_mut()
            .restore_untouched(super::restorable(saved.settings));
        if let (Some(image), Some(saved)) = (image, self.baseline) {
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
        // layout/settings.rs decodes these auxiliary fields only for prefix
        // layouts, which finish before the first command. A full-image read
        // can overlap input and has no such fields. Its controller settings
        // were merged through restore_untouched above.
        let extra = &mut app.link_mut().model_state;
        extra.gestures = saved.gestures;
        (extra.plasma.on, extra.plasma.in_sleep) = (saved.plasma, saved.plasma_in_sleep);
        extra.uv = saved.uv;
        extra.ionizer = saved.ionizer;
        let word = |property| LAYOUT.read(image, LAYOUT.slot(property)?);

        if CALIBRATED {
            if let Some(values) = calibration::load(image) {
                calibration::apply_speeds(app.controller_mut(), &values);
                // Even a command selecting the boot default can replace
                // a custom RPM that has no favorite index.
                self.favorite_level = if favorite_requested {
                    u8::MAX
                } else {
                    saved.settings.favorite_level
                };
                app.link_mut().set_eeprom_values(Some(values));
            }
        } else {
            // Only a verified, erased field carries a wire sentinel.
            self.favorite_unset = LAYOUT.favorite_erased(image);
            extra.favorite_unset = self.favorite_unset;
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
            if !favorite_requested && let Some(rpm) = saved.favorite_rpm {
                let _ = app
                    .controller_mut()
                    .apply(purifier_core::Request::SetFavoriteRpm(rpm));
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

    #[cfg(hardware = "za1")]
    pub(crate) fn gas(&self) -> product_inputs::Gas {
        self.baseline
            .and_then(|_| eeprom::recognised_image())
            .and_then(|image| LAYOUT.gas_state(image))
            .and_then(|state| product_inputs::Gas::restore(&state))
            .unwrap_or_default()
    }

    #[cfg(hardware = "za1")]
    pub(crate) fn note_gas(&mut self, history: [u8; 24]) {
        self.gas = Some(history);
    }

    /// Compare with the decoded image on the first pass, including requests
    /// that arrived during startup. Queue only mapped changes after that.
    pub(crate) fn observe(&mut self, app: &mut Appliance) {
        let Some(previous) = self.baseline else {
            return;
        };
        let next = requested(app);
        if next != previous {
            next.changes(MODEL, &previous, want_slot);
            self.baseline = Some(next);
        }
        if CALIBRATED {
            calibration::observe(app, &mut self.favorite_level);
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
