//! Settings, and the use of the filter on its tag.
//! One bus owner serializes all transactions, including climate on 4/4 Pro.
use crate::model;
use app_purifier::{Appliance, Stats, TagUser};
use drv_clrc663::{Clrc663, ntag, reg, select, xiaomi};
use drv_ee24::{CHUNK, Ee24, PAGE};
use embassy_time::{Delay, Duration, Instant, with_timeout};
use product_inputs::{
    Gas, Model, Reader,
    nv::{FOUR_MARKER, GAS_OFFSET, GAS_SLOTS, Layout, MARKER_OFFSET, Stored},
    reader,
};
use purifier_ports::Ports;
use purifier_sensors::storage::Codec;

fn layout() -> Layout {
    Layout::new(model())
}
// Read just the occupied prefix, rounded to the verified driver's chunk size.
// The physical capacity of these boards has not been established.
fn len() -> usize {
    layout().prefix_len().div_ceil(CHUNK) * CHUNK
}
/// The longest of the boards in this program.
const MAX: usize = {
    let model = if cfg!(feature = "f412") {
        Model::Meb1
    } else {
        Model::Za1
    };
    Layout::new(model).prefix_len().div_ceil(CHUNK) * CHUNK
};
fn eeprom() -> Ee24 {
    Ee24::new(0x50, len()).expect("EEPROM prefix")
}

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

/// Keep only the selected board's prefix. The confirmed copy changes after
/// successful read-back. The target copy can accept newer settings meanwhile.
pub(super) struct Storage {
    confirmed: [u8; MAX],
    target: [u8; MAX],
    snapshot: Option<Stored>,
    fahrenheit: bool,
    country: Option<i32>,
    stats: Option<Stats>,
    pending: Option<(core::ops::Range<usize>, u64)>,
    gas: Option<[u8; 24]>,
    reader: Probe,
}

impl Storage {
    pub(super) const fn new() -> Self {
        Self {
            confirmed: [0; MAX],
            target: [0; MAX],
            snapshot: None,
            fahrenheit: false,
            country: None,
            stats: None,
            pending: None,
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
            verified = eeprom()
                .load_verified(ports.storage(), &mut self.confirmed[..len()])
                .await
                .is_ok();
            if verified {
                break;
            }
        }
        let marker = &self.confirmed[MARKER_OFFSET..MARKER_OFFSET + 16];
        // Never reinterpret another board's known marker as Elite byte settings.
        let foreign = marker == b"smartmi_air_ma4\0"
            || (matches!(model(), Model::Meb1 | Model::Za1) && marker == FOUR_MARKER);
        if verified
            && !foreign
            && let Some(s) = Stored::decode(model(), &self.confirmed, requested(app))
        {
            self.target = self.confirmed;
            self.snapshot = Some(s);
            let extra = &mut app.link.product;
            extra.gestures = s.gestures;
            (extra.plasma.on, extra.plasma.in_sleep) = (s.plasma, s.plasma_in_sleep);
            extra.uv = s.uv;
            extra.ionizer = s.ionizer;
            if matches!(model(), Model::Mb5 | Model::Mb5a | Model::Vb4)
                && let Some(unit @ 1..=2) = layout().read(&self.confirmed, 40)
            {
                extra.fahrenheit = unit == 2;
            }
            self.fahrenheit = extra.fahrenheit;
            if four() {
                extra.country = layout()
                    .read(&self.confirmed, COUNTRY_SLOT)
                    .map(u32::cast_signed);
                self.country = extra.country;
            }
            let word = |slot: Option<usize>| layout().read(&self.confirmed, slot?);
            if let [Some(volume), Some(pm25_sum), Some(samples)] = stats_slots().map(word) {
                let stats = Stats {
                    volume,
                    pm25_sum,
                    samples,
                    running_s: word(use_time_slot()).unwrap_or_default(),
                };
                self.stats = Some(stats);
                app.restore_stats(stats);
            }
        }
        if self.snapshot.is_none() {
            app.storage_failed();
        }
        app.restore(self.snapshot.map(|s| s.settings));
        if four()
            && let Some(rpm) = self.snapshot.and_then(|s| s.favorite_rpm)
        {
            let _ = app.ctl.apply(purifier_core::Request::SetFavoriteRpm(rpm));
        }
    }

    /// Restore the six Smartmi words only after a verified boot read.
    pub(super) fn gas(&self) -> Gas {
        self.snapshot
            .and_then(|_| layout().gas_state(&self.confirmed))
            .and_then(|state| Gas::restore(&state))
            .unwrap_or_default()
    }

    /// Cache live gas history in RAM. There is no stock restart
    /// handoff, so checkpoint once at power-off instead of on each reading.
    pub(super) fn note_gas(&mut self, gas: &Gas) {
        if model() == Model::Za1 && self.snapshot.is_some() {
            self.gas = Some(gas.state());
        }
    }

    fn observe(&mut self, app: &Appliance) {
        let Some(previous) = self.snapshot else {
            return;
        };
        let next = requested(app);
        if previous.settings.power
            && !next.settings.power
            && let Some(state) = self.gas.take()
        {
            let _ = layout().write_gas_state(&mut self.target, &state);
        }
        if next != previous {
            next.update(model(), &mut self.target, &previous);
            self.snapshot = Some(next);
        }
        let unit = app.link.product.fahrenheit;
        if matches!(model(), Model::Mb5 | Model::Mb5a | Model::Vb4) && unit != self.fahrenheit {
            let _ = layout().write(&mut self.target, 40, if unit { 2 } else { 1 });
            self.fahrenheit = unit;
        }
        if let Some(stats) = app.stats()
            && self.stats != Some(stats)
        {
            let [volume, sum, samples] = stats_slots();
            for (slot, value) in [
                (volume, stats.volume),
                (sum, stats.pm25_sum),
                (samples, stats.samples),
                (use_time_slot(), stats.running_s),
            ] {
                if let Some(slot) = slot {
                    let _ = layout().write(&mut self.target, slot, value);
                }
            }
            self.stats = Some(stats);
        }
        let country = app.link.product.country;
        if four()
            && country != self.country
            && let Some(code) = country
        {
            let _ = layout().write(&mut self.target, COUNTRY_SLOT, code.cast_unsigned());
            self.country = country;
        }
    }

    /// Only write whole, individually mapped fields. Adjacent settings can
    /// share a page without reprogramming each other. The six gas words
    /// occupy one 24-byte record at the beginning of a single page.
    fn dirty(&self) -> Option<core::ops::Range<usize>> {
        if self.snapshot.is_none() || self.target == self.confirmed {
            return None;
        }
        for slot in 0..=0x3f {
            let Some(field) = layout().field(slot) else {
                continue;
            };
            if !field.writable {
                continue;
            }
            let start = usize::from(field.address);
            let range = if model() == Model::Za1 && GAS_SLOTS.contains(&slot) {
                GAS_OFFSET..GAS_OFFSET + 24
            } else {
                start..start + usize::from(field.width)
            };
            if self.target[range.clone()] != self.confirmed[range.clone()] {
                return Some(range);
            }
        }
        None
    }

    /// One transfer per pass. A read-back runs after the programming delay,
    /// leaving the controller free in between. The read-back becomes the
    /// confirmed copy even when the target changed again before this pass.
    async fn save(&mut self, ports: &mut Ports, now_ms: u64) {
        if let Some((range, due)) = self.pending.as_ref() {
            if now_ms >= *due {
                let mut check = [0; PAGE];
                let bytes = &mut check[..range.len()];
                if eeprom()
                    .read(ports.storage(), range.start, bytes)
                    .await
                    .is_ok()
                {
                    // A mismatch leaves the field dirty for the next pass.
                    self.confirmed[range.clone()].copy_from_slice(bytes);
                    self.pending = None;
                }
            }
            return;
        }
        let Some(range) = self.dirty() else {
            return;
        };
        let data = &self.target[range.clone()];
        // Even a reported bus failure can leave some bytes programmed.
        // Confirm the actual contents before attempting another write.
        let _ = eeprom()
            .write_page(ports.storage(), range.start, data)
            .await;
        self.pending = Some((range, Instant::now().as_millis().saturating_add(6)));
    }

    /// Reset, protocol start, tag selection and field shutdown share the loop
    /// with the motor. Never combine a timed RF exchange and a write cycle.
    pub(super) async fn tick(&mut self, ports: &mut Ports, app: &mut Appliance, now_ms: u64) {
        self.observe(app);
        if !self.reader.pass(ports, app, now_ms).await {
            self.save(ports, now_ms).await;
        }
    }
}

/// What only the 4 and 4 Pro store and do.
fn four() -> bool {
    matches!(model(), Model::Mb5 | Model::Mb5a | Model::Vb4)
}
/// Slots with cleaned air, the sum of the PM2.5 samples and their number.
fn stats_slots() -> [Option<usize>; 3] {
    match model() {
        Model::Mb5 | Model::Mb5a | Model::Vb4 => [Some(28), Some(29), Some(30)],
        Model::Za1 => [Some(6), Some(7), Some(8)],
        Model::Meb1 | Model::Mb3 => [None; 3],
    }
}
/// Slot with the seconds switched on.
fn use_time_slot() -> Option<usize> {
    (model() == Model::Za1).then_some(5)
}
/// EEPROM slot of the country on 4 and 4 Pro.
const COUNTRY_SLOT: usize = 23;
/// NTAG page with the filter's use in weighted seconds.
const USE_PAGE: u8 = 8;
/// First of the four pages that describe the filter.
const NAME_PAGE: u8 = 4;
/// Scans without a readable tag until the filter counts as missing.
const TRIES: u8 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Reset,
    AlternateRelease,
    AlternateVersion,
    Release,
    Version,
    Start,
    Select,
    /// The tag is selected and the field stays on up to the end.
    Read([u8; 7]),
    /// Its description, once per tag.
    Pages,
    Write(u32),
}
/// The reader of the filter's tag, one exchange per pass.
pub(super) struct Probe {
    phase: Phase,
    due: u64,
    tries: u8,
    /// The reader was reset because it did not start, and has not worked since.
    restarted: bool,
}

/// Limit of one exchange with the tag, or two short ones. The fan's supervisor
/// waits for the bus.
const EXCHANGE: Duration = Duration::from_millis(45);

impl Probe {
    pub(super) const fn new() -> Self {
        Self {
            phase: Phase::Reset,
            due: 0,
            tries: 0,
            restarted: false,
        }
    }

    /// One step when it is due. False: the bus is free for something else.
    pub(super) async fn pass(
        &mut self,
        ports: &mut Ports,
        app: &mut impl TagUser,
        now_ms: u64,
    ) -> bool {
        if self.phase == Phase::Start && app.take_scan() {
            self.tries = 0;
            self.due = now_ms;
        }
        let due = now_ms >= self.due;
        if due {
            self.step(ports, app).await;
        }
        due
    }

    /// The reader does not answer. It is reset once, which ends
    /// a hang. With that in vain a known tag waits for the next write or an
    /// opened door; otherwise the search goes on.
    fn failed(&mut self, app: &mut impl TagUser) {
        if !core::mem::replace(&mut self.restarted, true) {
            self.schedule(Phase::Reset, 0);
        } else if app.tag_known() {
            self.rest(app);
        } else {
            self.restarted = false;
            app.tag_missing();
            self.schedule(Phase::Reset, 5000);
        }
    }

    fn schedule(&mut self, phase: Phase, delay: u64) {
        self.phase = phase;
        self.due = Instant::now().as_millis().saturating_add(delay);
    }

    /// The scan is over. A known tag is read again when a door closed or when
    /// its use is to be written; a missing one is looked for again.
    async fn finish(&mut self, ports: &mut Ports, app: &mut impl TagUser, found: bool) {
        let _ = Clrc663::new(Delay).field(ports.storage(), false).await;
        if found || app.tag_known() {
            // Also after a scan that failed: with no door opened the filter is
            // still there. Its use goes on counting and is written next time.
            self.rest(app);
            return;
        }
        self.tries = self.tries.saturating_add(1).min(TRIES);
        if self.tries == TRIES {
            app.tag_missing();
        }
        self.schedule(Phase::Start, if self.tries < TRIES { 100 } else { 5000 });
    }

    /// Nothing to do until a door closes or the next write is due.
    fn rest(&mut self, app: &mut impl TagUser) {
        app.tag_written();
        self.tries = 0;
        self.restarted = false;
        self.schedule(Phase::Start, 0);
        self.due = u64::MAX;
    }

    async fn step(&mut self, ports: &mut Ports, app: &mut impl TagUser) {
        let mut chip = Clrc663::new(Delay);
        match self.phase {
            Phase::Reset => {
                let elite = model() == Model::Meb1;
                ports.rfid_reset(!elite);
                self.schedule(
                    if elite {
                        Phase::AlternateRelease
                    } else {
                        Phase::Release
                    },
                    10,
                );
            }
            Phase::AlternateRelease => {
                ports.rfid_reset(true);
                self.schedule(Phase::AlternateVersion, 10);
            }
            Phase::AlternateVersion => {
                let id = chip.read(ports.storage(), 0x37).await.ok();
                if reader(model(), id, None) == Reader::Alternate {
                    // Inverse reset polarity and FIFO 0x09 require another
                    // driver. Leave that reader in reset and never send CLRC
                    // register writes to it.
                    ports.rfid_reset(false);
                    app.tag_present(false);
                    self.due = u64::MAX;
                } else {
                    self.schedule(Phase::Release, 0);
                }
            }
            Phase::Release => {
                ports.rfid_reset(false);
                self.schedule(Phase::Version, 10);
            }
            Phase::Version => {
                let version = chip.read(ports.storage(), reg::VERSION).await.ok();
                if reader(model(), None, version) == Reader::Clrc663 {
                    self.schedule(Phase::Start, 0);
                } else {
                    self.failed(app);
                }
            }
            Phase::Start => {
                let bus = ports.storage();
                if matches!(
                    with_timeout(Duration::from_millis(35), chip.start(bus)).await,
                    Ok(Ok(_))
                ) {
                    self.restarted = false;
                    self.schedule(Phase::Select, 0);
                } else {
                    let _ = chip.field(bus, false).await;
                    self.failed(app);
                }
            }
            Phase::Select => {
                let bus = ports.storage();
                // Version detection alone cannot indicate a filter. Require
                // a completed anticollision cascade with a seven-byte UID.
                let selected =
                    with_timeout(Duration::from_millis(45), select(&mut chip, bus)).await;
                let uid = match &selected {
                    Ok(Ok(tag)) if tag.sak == 0 => <[u8; 7]>::try_from(tag.uid()).ok(),
                    _ => None,
                };
                match uid {
                    Some(uid) => self.schedule(Phase::Read(uid), 0),
                    None => self.finish(ports, app, false).await,
                }
            }
            Phase::Read(uid) => {
                let bus = ports.storage();
                let read = async {
                    ntag::pwd_auth(&mut chip, bus, xiaomi::password(&uid)).await?;
                    ntag::read(&mut chip, bus, USE_PAGE).await
                };
                let Ok(Ok([a, b, c, d, ..])) = with_timeout(EXCHANGE, read).await else {
                    self.finish(ports, app, false).await;
                    return;
                };
                if app.tag_read(uid, u32::from_le_bytes([a, b, c, d])) {
                    self.schedule(Phase::Write(app.filter_use()), 0);
                } else if app.tag_unnamed() {
                    self.schedule(Phase::Pages, 0);
                } else {
                    self.finish(ports, app, true).await;
                }
            }
            Phase::Pages => {
                // Without an answer the next scan asks again.
                let read = ntag::read(&mut chip, ports.storage(), NAME_PAGE);
                if let Ok(Ok(pages)) = with_timeout(EXCHANGE, read).await {
                    app.tag_pages(pages);
                }
                self.finish(ports, app, true).await;
            }
            Phase::Write(value) => {
                let bytes = value.to_le_bytes();
                let write = ntag::write(&mut chip, ports.storage(), USE_PAGE, bytes);
                // A write that failed or went wrong shows at the next one: the
                // tag is read first, and its page compared.
                let _ = with_timeout(EXCHANGE, write).await;
                self.finish(ports, app, true).await;
            }
        }
    }
}
