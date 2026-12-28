//! Restore the mapped EEPROM prefix and stage updates for the EEPROM task.
//! The climate task uses the same bus on 4 and 4 Pro, between two transfers.
use crate::runtime::shared_bus::SharedBus;
use crate::{MODEL, storage::eeprom::LEN};
use product_inputs::Hardware;
use purifier::{Appliance, Stats};
use purifier_sensors::bus::Shared;
use purifier_storage::layout::{Layout, Property, Stored};

const LAYOUT: Layout = Layout::new(MODEL);
fn requested(app: &Appliance) -> Stored {
    let extra = app.link().model_state;
    Stored {
        settings: app.settings(),
        gestures: extra.gestures,
        plasma: extra.plasma.on,
        plasma_in_sleep: extra.plasma.in_sleep,
        uv: extra.uv,
        ionizer: extra.ionizer,
        favorite_rpm: app.controller().favorite_rpm().map(|(rpm, _)| rpm),
    }
}

/// Only the occupied prefix is needed for decoding and staging changes.
/// The shared writer confirms each mapped field by reading it back.
pub(crate) struct PrefixSettings {
    target: [u8; LEN],
    snapshot: Option<Stored>,
    favorite_unset: bool,
    fahrenheit: Option<bool>,
    country: Option<i32>,
    stats: Option<Stats>,
    gas: Option<[u8; 24]>,
    bus: &'static SharedBus,
}

impl PrefixSettings {
    pub(crate) const fn new(bus: &'static SharedBus) -> Self {
        Self {
            target: [0; LEN],
            snapshot: None,
            favorite_unset: false,
            fahrenheit: None,
            country: None,
            stats: None,
            gas: None,
            bus,
        }
    }

    /// Resolve settings before enabling operator input. An unreadable image
    /// leaves writes disabled while the controller uses its stopped defaults.
    pub(crate) async fn load(&mut self, app: &mut Appliance) {
        let verified = crate::storage::eeprom::load(&mut Shared(self.bus), &mut self.target).await
            == Some(true);
        if verified && let Some(s) = Stored::decode(MODEL, &self.target, requested(app)) {
            self.snapshot = Some(s);
            let extra = &mut app.link_mut().model_state;
            extra.gestures = s.gestures;
            (extra.plasma.on, extra.plasma.in_sleep) = (s.plasma, s.plasma_in_sleep);
            extra.uv = s.uv;
            extra.ionizer = s.ionizer;
            let word = |property| LAYOUT.read(&self.target, LAYOUT.slot(property)?);
            // Only a verified, erased field carries a wire sentinel. An unreadable
            // image or a malformed nonblank value keeps the normal fallback.
            self.favorite_unset = LAYOUT.favorite_erased(&self.target);
            extra.favorite_unset = self.favorite_unset;
            let unit = word(Property::TemperatureUnit);
            extra.unit_unset = unit == Some(u32::MAX);
            if let Some(unit @ 1..=2) = unit {
                extra.fahrenheit = unit == 2;
            }
            self.fahrenheit = (!extra.unit_unset).then_some(extra.fahrenheit);
            if LAYOUT.slot(Property::Country).is_some() {
                extra.country = word(Property::Country).map(u32::cast_signed);
                self.country = extra.country;
            }
            if let (Some(volume), Some(pm25_sum), Some(samples)) = (
                word(Property::CleanedAir),
                word(Property::Pm25Sum),
                word(Property::Pm25Samples),
            ) {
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
        if self.snapshot.is_none() {
            app.storage_failed();
        }
        app.restore(
            self.snapshot
                .map(|s| crate::storage::restorable(s.settings)),
        );
        if matches!(MODEL.hardware(), Hardware::Mb5 | Hardware::Vb4)
            && let Some(rpm) = self.snapshot.and_then(|s| s.favorite_rpm)
        {
            let _ = app
                .controller_mut()
                .apply(purifier_core::Request::SetFavoriteRpm(rpm));
        }
    }

    #[cfg(hardware = "za1")]
    /// Restore the six Smartmi words only after a verified boot read.
    pub(crate) fn gas(&self) -> product_inputs::Gas {
        self.snapshot
            .and_then(|_| LAYOUT.gas_state(&self.target))
            .and_then(|state| product_inputs::Gas::restore(&state))
            .unwrap_or_default()
    }

    #[cfg(hardware = "za1")]
    /// Cache live gas history in RAM. There is no stock restart
    /// handoff, so checkpoint once at power-off instead of on each reading.
    pub(crate) fn note_gas(&mut self, history: [u8; 24]) {
        if self.snapshot.is_some() {
            self.gas = Some(history);
        }
    }

    pub(crate) fn observe(&mut self, app: &Appliance) {
        let Some(previous) = self.snapshot else {
            return;
        };
        let next = requested(app);
        let mut changed = false;
        if previous.settings.power
            && !next.settings.power
            && let Some(state) = self.gas.take()
        {
            changed |= LAYOUT.write_gas_state(&mut self.target, &state);
        }
        if next != previous {
            changed |= next.update(MODEL, &mut self.target, &previous);
            self.snapshot = Some(next);
        }
        let extra = &app.link().model_state;
        if self.favorite_unset && !extra.favorite_unset {
            changed |= next.initialize_favorite(MODEL, &mut self.target);
            self.favorite_unset = false;
        }
        let unit = extra.fahrenheit;
        if !extra.unit_unset
            && Some(unit) != self.fahrenheit
            && let Some(slot) = LAYOUT.slot(Property::TemperatureUnit)
        {
            changed |= LAYOUT.write(&mut self.target, slot, if unit { 2 } else { 1 });
            self.fahrenheit = Some(unit);
        }
        if let Some(stats) = app.stats()
            && self.stats != Some(stats)
        {
            for (property, value) in [
                (Property::CleanedAir, stats.volume),
                (Property::Pm25Sum, stats.pm25_sum),
                (Property::Pm25Samples, stats.samples),
                (Property::RunningSeconds, stats.running_s),
            ] {
                if let Some(slot) = LAYOUT.slot(property) {
                    changed |= LAYOUT.write(&mut self.target, slot, value);
                }
            }
            self.stats = Some(stats);
        }
        let country = app.link().model_state.country;
        if country != self.country
            && let Some(slot) = LAYOUT.slot(Property::Country)
            && let Some(code) = country
        {
            changed |= LAYOUT.write(&mut self.target, slot, code.cast_unsigned());
            self.country = country;
        }
        if changed {
            crate::storage::eeprom::SETTINGS.stage(&self.target);
        }
    }
}
