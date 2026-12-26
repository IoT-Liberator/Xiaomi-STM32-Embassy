//! Filter tag discovery, reading and accounting.
use super::{Appliance, Hardware, MODEL, Ports};
use drv_clrc663::{Clrc663, ntag, reg, select, xiaomi};
use embassy_time::{Delay, Duration, Instant, with_timeout};
use product_inputs::{Reader, reader};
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
pub(super) struct Probe {
    phase: Phase,
    due: u64,
    tries: u8,
    /// The reader was reset because it did not start, and has not worked since.
    restarted: bool,
}

/// Limit of one exchange with the tag, or two short ones.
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
    pub(super) fn due(&mut self, app: &mut Appliance, now_ms: u64) -> bool {
        if self.phase == Phase::Start && app.take_scan() {
            self.tries = 0;
            self.due = now_ms;
        }
        now_ms >= self.due
    }

    /// The reader does not answer. It is reset once, which ends
    /// a hang. With that in vain a known tag waits for the next write or an
    /// opened door; otherwise the search goes on.
    fn failed(&mut self, app: &mut Appliance) {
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
    async fn finish(&mut self, ports: &mut Ports, app: &mut Appliance, found: bool) {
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
    fn rest(&mut self, app: &mut Appliance) {
        app.tag_written();
        self.tries = 0;
        self.restarted = false;
        self.schedule(Phase::Start, 0);
        self.due = u64::MAX;
    }

    pub(super) async fn step(&mut self, ports: &mut Ports, app: &mut Appliance) {
        let mut chip = Clrc663::new(Delay);
        match self.phase {
            Phase::Reset => {
                let elite = MODEL.hardware() == Hardware::Meb1;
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
                if reader(MODEL, id, None) == Reader::Alternate {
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
                if reader(MODEL, None, version) == Reader::Clrc663 {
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
