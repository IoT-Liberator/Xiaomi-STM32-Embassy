//! Settings, and the use of the filter on its tag.
//! One bus owner serializes all transactions, including climate on 4/4 Pro.
use crate::MODEL;
mod tag;
use drv_ee24::{CHUNK, Ee24};
use embassy_time::Delay;
use product_inputs::{
    Gas, Hardware,
    nv::{Layout, Stored},
};
use purifier::{Appliance, Stats};
use purifier_boards::Ports;
use purifier_sensors::storage::Storage as SettingsMemory;
use tag::Probe;

const LAYOUT: Layout = Layout::new(MODEL);
// Read just the occupied prefix, rounded to the verified driver's chunk size.
// The physical capacity of these boards has not been established.
const LEN: usize = LAYOUT.prefix_len().div_ceil(CHUNK) * CHUNK;
const EEPROM: Ee24 = match Ee24::new(0x50, LEN) {
    Some(device) => device,
    None => panic!("invalid EEPROM prefix"),
};

fn requested(app: &Appliance) -> Stored {
    let extra = app.link.product;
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
pub(super) struct Storage {
    memory: SettingsMemory<Layout, 64>,
    target: [u8; LEN],
    snapshot: Option<Stored>,
    fahrenheit: bool,
    country: Option<i32>,
    stats: Option<Stats>,
    cursor: usize,
    gas: Option<[u8; 24]>,
    reader: Probe,
}

impl Storage {
    pub(super) const fn new() -> Self {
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
        }
    }

    /// Resolve settings before enabling operator input. An unreadable image
    /// leaves writes disabled while the controller uses its stopped defaults.
    pub(super) async fn load(&mut self, ports: &mut Ports, app: &mut Appliance) {
        // A bus that was blocked is free after the first try.
        let mut verified = false;
        for _ in 0..LOADS {
            if let Ok(recognised) = self.memory.load(ports.storage(), &mut self.target).await {
                verified = recognised;
                break;
            }
        }
        if verified && let Some(s) = Stored::decode(MODEL, &self.target, requested(app)) {
            self.snapshot = Some(s);
            let extra = &mut app.link.product;
            extra.gestures = s.gestures;
            (extra.plasma.on, extra.plasma.in_sleep) = (s.plasma, s.plasma_in_sleep);
            extra.uv = s.uv;
            extra.ionizer = s.ionizer;
            if matches!(MODEL.hardware(), Hardware::Mb5 | Hardware::Vb4)
                && let Some(unit @ 1..=2) = LAYOUT.read(&self.target, 40)
            {
                extra.fahrenheit = unit == 2;
            }
            self.fahrenheit = extra.fahrenheit;
            if FOUR {
                extra.country = LAYOUT
                    .read(&self.target, COUNTRY_SLOT)
                    .map(u32::cast_signed);
                self.country = extra.country;
            }
            let word = |slot: Option<usize>| LAYOUT.read(&self.target, slot?);
            if let [Some(volume), Some(pm25_sum), Some(samples)] = STATS_SLOTS.map(word) {
                let stats = Stats {
                    volume,
                    pm25_sum,
                    samples,
                    running_s: word(USE_TIME_SLOT).unwrap_or_default(),
                };
                self.stats = Some(stats);
                app.restore_stats(stats);
            }
        }
        if self.snapshot.is_none() {
            app.storage_failed();
        }
        app.restore(self.snapshot.map(|s| s.settings));
        if FOUR && let Some(rpm) = self.snapshot.and_then(|s| s.favorite_rpm) {
            let _ = app.ctl.apply(purifier_core::Request::SetFavoriteRpm(rpm));
        }
    }

    /// Restore the six Smartmi words only after a verified boot read.
    pub(super) fn gas(&self) -> Gas {
        self.snapshot
            .and_then(|_| LAYOUT.gas_state(&self.target))
            .and_then(|state| Gas::restore(&state))
            .unwrap_or_default()
    }

    /// Cache live gas history in RAM. There is no stock restart
    /// handoff, so checkpoint once at power-off instead of on each reading.
    pub(super) fn note_gas(&mut self, gas: &Gas) {
        if MODEL.hardware() == Hardware::Za1 && self.snapshot.is_some() {
            self.gas = Some(gas.state());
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
        let unit = app.link.product.fahrenheit;
        if matches!(MODEL.hardware(), Hardware::Mb5 | Hardware::Vb4) && unit != self.fahrenheit {
            changed |= LAYOUT.write(&mut self.target, 40, if unit { 2 } else { 1 });
            self.fahrenheit = unit;
        }
        if let Some(stats) = app.stats()
            && self.stats != Some(stats)
        {
            let [volume, sum, samples] = STATS_SLOTS;
            for (slot, value) in [
                (volume, stats.volume),
                (sum, stats.pm25_sum),
                (samples, stats.samples),
                (USE_TIME_SLOT, stats.running_s),
            ] {
                if let Some(slot) = slot {
                    changed |= LAYOUT.write(&mut self.target, slot, value);
                }
            }
            self.stats = Some(stats);
        }
        let country = app.link.product.country;
        if FOUR
            && country != self.country
            && let Some(code) = country
        {
            changed |= LAYOUT.write(&mut self.target, COUNTRY_SLOT, code.cast_unsigned());
            self.country = country;
        }
        if changed {
            self.memory.stage(&self.target);
        }
    }

    /// Reset, protocol start, tag selection and field shutdown share the loop
    /// with settings writes. Never combine a timed RF exchange and a write cycle.
    pub(super) async fn tick(&mut self, ports: &mut Ports, app: &mut Appliance, now_ms: u64) {
        self.observe(app);
        if self.reader.due(app, now_ms) {
            self.reader.step(ports, app).await;
        } else if self.snapshot.is_some() {
            self.memory
                .flush_next(&mut self.cursor, ports.storage(), &mut Delay)
                .await;
        }
    }
}

/// What only the 4 and 4 Pro store and do.
const FOUR: bool = matches!(MODEL.hardware(), Hardware::Mb5 | Hardware::Vb4);
/// Slots with cleaned air, the sum of the PM2.5 samples and their number.
const STATS_SLOTS: [Option<usize>; 3] = match MODEL.hardware() {
    Hardware::Mb5 | Hardware::Vb4 => [Some(28), Some(29), Some(30)],
    Hardware::Za1 => [Some(6), Some(7), Some(8)],
    Hardware::Meb1 | Hardware::Mb3 => [None; 3],
};
/// Slot with the seconds switched on.
const USE_TIME_SLOT: Option<usize> = match MODEL.hardware() {
    Hardware::Za1 => Some(5),
    _ => None,
};
/// EEPROM slot of the country on 4 and 4 Pro.
const COUNTRY_SLOT: usize = 23;
