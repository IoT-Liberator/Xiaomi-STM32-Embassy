//! OLED panel task: draws the UI of `ui-3h` from the state the control task publishes, and runs
//! the front-panel gestures (`ui_3h::input`) on the key edges of the button and touch tasks.
//! Gestures work without a display; their effects go to the control task.
//!
//! Every [`TICK_MS`], or sooner when something is published, the task renders the top layer
//! into its frame and sends the frame only when it changed (a hash of the bytes). Brightness
//! follows the UI: the panel goes off before a dark frame and comes on after a fresh one.
//!
//! A transfer error sets the panel up again after a pause, so a missing or failing panel (the
//! bench board may have none) cannot hold the task in a tight loop.
use core::cell::RefCell;
use drv_ssd1327::{Brightness, Framebuffer, Interface, Ssd1327};
use embassy_futures::select::{Either3, select3};
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use link_service::QrRequest;
use ui_3h::input::{Effect, Effects, Key, Panel};
use ui_3h::{Note, Overlay, Status, Ui};

/// Pause before a new set-up after a transfer error, in milliseconds.
const RETRY_MS: u64 = 1_000;
/// Frame period: blinking icons, timers and the burn-in shift need no faster.
const TICK_MS: u64 = 100;

struct Shared {
    status: Option<Status>,
    qr: Option<QrRequest>,
    identify: Option<u16>,
    input: bool,
    note: Option<Note>,
}

static SHARED: Mutex<CriticalSectionRawMutex, RefCell<Shared>> = Mutex::new(RefCell::new(Shared {
    status: None,
    qr: None,
    identify: None,
    input: false,
    note: None,
}));
static CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Debounced key edges: time in milliseconds since boot, key, pressed.
static KEY_EDGES: Channel<CriticalSectionRawMutex, (u64, Key, bool), 8> = Channel::new();
/// What the gestures ask of the control task.
pub static PANEL_EFFECTS: Channel<CriticalSectionRawMutex, Effect, 8> = Channel::new();

/// A debounced key edge from the button or touch task.
pub fn key(key: Key, down: bool, at_ms: u64) {
    if KEY_EDGES.try_send((at_ms, key, down)).is_err() {
        defmt::warn!("panel: key edge dropped");
    }
}

/// Publish the state to draw. Network changes arrive here too and change the screen without
/// waking the panel.
pub fn publish(status: Status) {
    let changed = SHARED.lock(|s| {
        let mut s = s.borrow_mut();
        let changed = s.status != Some(status);
        s.status = Some(status);
        changed
    });
    if changed {
        CHANGED.signal(());
    }
}

/// Hand over a pairing-code request from the link (already checked there).
pub fn qr(request: QrRequest) {
    SHARED.lock(|s| s.borrow_mut().qr = Some(request));
    CHANGED.signal(());
}

/// Hand over an identify request from the link: seconds to blink, 0 to stop.
pub fn identify(seconds: u16) {
    SHARED.lock(|s| s.borrow_mut().identify = Some(seconds));
    CHANGED.signal(());
}

/// A local input (touch, button, door): wakes the panel for a while.
pub fn local_input() {
    SHARED.lock(|s| s.borrow_mut().input = true);
    CHANGED.signal(());
}

/// Show a short note, such as the filter life at power on.
pub fn note(note: Note) {
    SHARED.lock(|s| s.borrow_mut().note = Some(note));
    CHANGED.signal(());
}

struct Bus(board_3h::OledBus);

impl Bus {
    fn send(&mut self, data: bool, bytes: &[u8]) -> Result<(), embassy_stm32::spi::Error> {
        if data {
            self.0.dc.set_high();
        } else {
            self.0.dc.set_low();
        }
        self.0.cs.set_low();
        let result = self.0.spi.blocking_write(bytes);
        self.0.cs.set_high();
        result
    }
}

impl Interface for Bus {
    type Error = embassy_stm32::spi::Error;
    async fn command(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.send(false, bytes)
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.send(true, bytes)
    }
}

async fn reset(bus: &mut Bus) {
    bus.0.reset.set_low();
    Timer::after(Duration::from_millis(board_3h::OLED_RESET_MS)).await;
    bus.0.reset.set_high();
    Timer::after(Duration::from_millis(board_3h::OLED_RESET_WAIT_MS)).await;
}

/// FNV-1a of the frame, to skip sending an unchanged one.
fn hash(frame: &Framebuffer) -> u32 {
    frame.bytes().iter().fold(0x811c_9dc5, |h, &b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// Apply what the other tasks handed over; returns the status to draw.
fn take_shared(ui: &mut Ui, now: u64) -> Option<Status> {
    let (status, qr, identify, input, note) = SHARED.lock(|s| {
        let mut s = s.borrow_mut();
        (
            s.status,
            s.qr.take(),
            s.identify.take(),
            core::mem::take(&mut s.input),
            s.note.take(),
        )
    });
    match qr {
        Some(QrRequest::Show(show)) => {
            // The link checked the request with the same encoder, so this does not fail.
            let timeout = u32::from(show.timeout_s);
            if ui
                .show_qr(show.payload(), show.manual(), timeout, now)
                .is_err()
            {
                defmt::warn!("oled: pairing code refused");
            }
        }
        Some(QrRequest::Window(timeout_s)) => ui.show_window(u32::from(timeout_s), now),
        Some(QrRequest::Hide) => ui.hide_qr(),
        None => {}
    }
    if let Some(seconds) = identify {
        ui.identify(u32::from(seconds), now);
    }
    if input {
        ui.input(now);
    }
    if let Some(n) = note {
        ui.show(Overlay::Note(n), now);
    }
    status
}

/// Feed the gesture engine the key edges that arrived, then its timers; hand the effects to
/// the control task.
fn run_panel(
    input: &mut Panel,
    ui: &mut Ui,
    status: &Status,
    first: Option<(u64, Key, bool)>,
    now: u64,
) {
    let send = |effects: Effects| {
        for e in effects.iter() {
            if PANEL_EFFECTS.try_send(e).is_err() {
                defmt::warn!("panel: effect dropped");
            }
        }
    };
    let mut edge = first.or_else(|| KEY_EDGES.try_receive().ok());
    while let Some((at, key, down)) = edge {
        send(input.key(key, down, at, status, ui));
        edge = KEY_EDGES.try_receive().ok();
    }
    send(input.tick(now, status, ui));
}

#[embassy_executor::task]
pub async fn oled_task(bus: board_3h::OledBus) {
    let mut bus = Bus(bus);
    reset(&mut bus).await;
    let mut panel = Ssd1327::new(bus);
    let mut ui = Ui::new();
    let mut input = Panel::new();
    let mut frame = Framebuffer::new();
    ui.boot(Instant::now().as_millis());
    let mut ready = false;
    let mut retry_at = 0u64;
    // Hash of the frame on the panel; `None` forces the next frame out.
    let mut sent: Option<u32> = None;
    let mut errors = 0u32;
    let mut edge = None;
    loop {
        let now = Instant::now().as_millis();
        let status = take_shared(&mut ui, now);
        // Keys work without a panel (the bench board may have none).
        if let Some(status) = status.as_ref() {
            run_panel(&mut input, &mut ui, status, edge.take(), now);
        }
        if !ready && now >= retry_at {
            ready = panel.init().await.is_ok();
            sent = None;
            if !ready {
                errors = errors.saturating_add(1);
                if errors.is_power_of_two() {
                    defmt::warn!("oled: SPI2 errors: {}", errors);
                }
                retry_at = now.saturating_add(RETRY_MS);
            }
        }
        if ready && let Some(status) = status {
            let brightness = ui.render(now, &status, &mut frame).brightness;
            let h = hash(&frame);
            let result = if brightness == Brightness::Off {
                // Dark: switch off; the frame goes out when the panel comes back.
                sent = None;
                panel.set_brightness(Brightness::Off).await
            } else if sent == Some(h) {
                panel.set_brightness(brightness).await
            } else {
                match panel.flush(&frame).await {
                    Ok(()) => {
                        sent = Some(h);
                        panel.set_brightness(brightness).await
                    }
                    Err(e) => Err(e),
                }
            };
            ready = result.is_ok();
            if !ready {
                retry_at = Instant::now().as_millis().saturating_add(RETRY_MS);
            }
        }
        if let Either3::Third(e) = select3(
            Timer::after(Duration::from_millis(TICK_MS)),
            CHANGED.wait(),
            KEY_EDGES.receive(),
        )
        .await
        {
            edge = Some(e);
        }
    }
}
