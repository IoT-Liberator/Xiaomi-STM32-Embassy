//! Restore the mapped EEPROM prefix and alternate pending writes with filter tag reads.
//! The climate task uses the same bus on 4 and 4 Pro, between two transfers.
use super::tag_poll::Probe;
use crate::MODEL;
use crate::runtime::shared_bus::SharedBus;
use drv_ee24::{CHUNK, Ee24};
use embassy_time::Delay;
use product_inputs::Hardware;
use purifier::{Appliance, Stats};
use purifier_boards::Ports;
use purifier_sensors::bus::Shared;
use purifier_storage::Storage as SettingsMemory;
use purifier_storage::layout::{Layout, Property, Stored};

const LAYOUT: Layout = Layout::new(MODEL);
// Read just the occupied prefix, rounded to the verified driver's chunk size.
// The physical capacity of these boards has not been established.
const LEN: usize = LAYOUT.prefix_len().div_ceil(CHUNK) * CHUNK;
const EEPROM: Ee24 = match Ee24::new(0x50, LEN) {
    Some(device) => device,
    None => panic!("invalid EEPROM prefix"),
};

fn requested(app: &Appliance) -> Stored {
    let extra = app.link.model_state;
    Stored {
        settings: app.ctl.settings(),
        gestures: extra.gestures,
        plasma: extra.plasma.on,
        plasma_in_sleep: extra.plasma.in_sleep,
        uv: extra.uv,
        ionizer: extra.ionizer,
        favorite_rpm: app.ctl.favorite_rpm().map(|(rpm, _)| rpm),
    }
}

/// Tries to read the settings at the start.
const LOADS: u8 = 3;

/// Only the occupied prefix is needed for decoding and staging changes.
/// The shared writer confirms each mapped field by reading it back.
pub(crate) struct Storage {
    memory: SettingsMemory<Layout, 64>,
    target: [u8; LEN],
    snapshot: Option<Stored>,
    fahrenheit: bool,
    country: Option<i32>,
    stats: Option<Stats>,
    cursor: usize,
    gas: Option<[u8; 24]>,
    reader: Probe,
    bus: &'static SharedBus,
}

impl Storage {
    pub(crate) const fn new(bus: &'static SharedBus) -> Self {
        Self {
            memory: SettingsMemory::new(EEPROM, LAYOUT),
            target: [0; LEN],
            snapshot: None,
            fahrenheit: false,
            country: None,
            stats: None,
            cursor: 0,
            gas: None,
            reader: Probe::new(),
            bus,
        }
    }

    /// Resolve settings before enabling operator input. An unreadable image
    /// leaves writes disabled while the controller uses its stopped defaults.
    pub(crate) async fn load(&mut self, app: &mut Appliance) {
        // A bus that was blocked is free after the first try.
        let mut verified = false;
        for _ in 0..LOADS {
            if let Ok(recognised) = self
                .memory
                .load(&mut Shared(self.bus), &mut self.target)
                .await
            {
                verified = recognised;
                break;
            }
        }
        if verified && let Some(s) = Stored::decode(MODEL, &self.target, requested(app)) {
            self.snapshot = Some(s);
            let extra = &mut app.link.model_state;
            extra.gestures = s.gestures;
            (extra.plasma.on, extra.plasma.in_sleep) = (s.plasma, s.plasma_in_sleep);
            extra.uv = s.uv;
            extra.ionizer = s.ionizer;
            let word = |property| LAYOUT.read(&self.target, LAYOUT.slot(property)?);
            if let Some(unit @ 1..=2) = word(Property::TemperatureUnit) {
                extra.fahrenheit = unit == 2;
            }
            self.fahrenheit = extra.fahrenheit;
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
        app.restore(self.snapshot.map(|s| s.settings));
        if matches!(MODEL.hardware(), Hardware::Mb5 | Hardware::Vb4)
            && let Some(rpm) = self.snapshot.and_then(|s| s.favorite_rpm)
        {
            let _ = app.ctl.apply(purifier_core::Request::SetFavoriteRpm(rpm));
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

    fn observe(&mut self, app: &Appliance) {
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
        let unit = app.link.model_state.fahrenheit;
        if unit != self.fahrenheit
            && let Some(slot) = LAYOUT.slot(Property::TemperatureUnit)
        {
            changed |= LAYOUT.write(&mut self.target, slot, if unit { 2 } else { 1 });
            self.fahrenheit = unit;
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
        let country = app.link.model_state.country;
        if country != self.country
            && let Some(slot) = LAYOUT.slot(Property::Country)
            && let Some(code) = country
        {
            changed |= LAYOUT.write(&mut self.target, slot, code.cast_unsigned());
            self.country = country;
        }
        if changed {
            self.memory.stage(&self.target);
        }
    }

    /// Reset, protocol start, tag selection and field shutdown share the loop
    /// with settings writes. Never combine a timed RF exchange and a write cycle.
    pub(crate) async fn tick(&mut self, ports: &mut Ports, app: &mut Appliance, now_ms: u64) {
        self.observe(app);
        if self.reader.due(app, now_ms) {
            self.reader.step(ports, self.bus, app).await;
        } else if self.snapshot.is_some() {
            self.memory
                .flush_next(&mut self.cursor, &mut Shared(self.bus), &mut Delay)
                .await;
        }
    }
}
