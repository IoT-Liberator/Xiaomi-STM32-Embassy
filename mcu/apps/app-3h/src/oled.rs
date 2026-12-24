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
use drv_ssd1327::{Interface, Ssd1327};
use embassy_futures::select::{Either3, select3};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Timer};
use link_service::QrRequest;
use panel_service::{Mailbox, Screen};
use ui_3h::input::{Effect, Key, Panel};
use ui_3h::{Edge, Note, Status, Ui};

/// Pause before a new set-up after a transfer error, in milliseconds.
const RETRY_MS: u64 = 1_000;
/// Frame period: blinking icons, timers and the burn-in shift need no faster.
const TICK_MS: u64 = 100;

static SHARED: Mailbox<QrRequest> = Mailbox::new();
/// Debounced key edges: time in milliseconds since boot, key, pressed.
static KEY_EDGES: Channel<CriticalSectionRawMutex, Edge<Key>, 8> = Channel::new();
/// What the gestures ask of the control task.
pub static PANEL_EFFECTS: Channel<CriticalSectionRawMutex, Effect, 8> = Channel::new();

/// A debounced key edge from the button or touch task.
pub fn key(edge: Edge<Key>) {
    if KEY_EDGES.try_send(edge).is_err() {
        defmt::warn!("panel: key edge dropped");
    }
}

/// Publish the state to draw. Network changes arrive here too and change the screen without
/// waking the panel.
pub fn publish(status: Status) {
    SHARED.publish(status);
}

/// Hand over a pairing-code request from the link (already checked there).
pub fn qr(request: QrRequest) {
    SHARED.qr(request);
}

/// Hand over an identify request from the link: seconds to blink, 0 to stop.
pub fn identify(seconds: u16) {
    SHARED.identify(seconds);
}

/// A local input (touch, button, door): wakes the panel for a while.
pub fn local_input() {
    SHARED.input();
}

/// Show a short note, such as the filter life at power on.
pub fn note(note: Note) {
    SHARED.note(note);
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

/// Apply what the other tasks handed over; returns the status to draw.
fn take_shared(ui: &mut Ui, now: u64) -> Option<Status> {
    SHARED.apply(ui, now, |ui, qr| match qr {
        QrRequest::Show(show) => {
            // The link checked the request with the same encoder, so this does not fail.
            let timeout = u32::from(show.timeout_s);
            if ui
                .show_qr(show.payload(), show.manual(), timeout, now)
                .is_err()
            {
                defmt::warn!("oled: pairing code refused");
            }
        }
        QrRequest::Window(timeout_s) => ui.show_window(u32::from(timeout_s), now),
        QrRequest::Hide => ui.hide_qr(),
    })
}

/// Feed the gesture engine the key edges that arrived, then its timers; hand the effects to
/// the control task.
fn run_panel(input: &mut Panel, ui: &mut Ui, status: &Status, first: Option<Edge<Key>>, now: u64) {
    let edges = first
        .into_iter()
        .chain(core::iter::from_fn(|| KEY_EDGES.try_receive().ok()));
    input.dispatch(ui, status, edges, now, |effect| {
        if PANEL_EFFECTS.try_send(effect).is_err() {
            defmt::warn!("panel: effect dropped");
        }
    });
}

#[embassy_executor::task]
pub async fn oled_task(bus: board_3h::OledBus) {
    let mut bus = Bus(bus);
    reset(&mut bus).await;
    let mut panel = Ssd1327::new(bus);
    let mut screen = Screen::new(Ui::new());
    let mut input = Panel::new();
    let now = || Instant::now().as_millis();
    screen.ui.boot(now());
    let mut errors = 0u32;
    let mut edge = None;
    loop {
        let status = take_shared(&mut screen.ui, now());
        let result = screen
            .tick(
                &mut panel,
                status.as_ref(),
                now,
                RETRY_MS,
                |ui, status, at| {
                    board_3h::boot_attempt::note_step(board_3h::boot_attempt::step::DISPLAY);
                    run_panel(&mut input, ui, status, edge.take(), at);
                },
            )
            .await;
        if result.is_err() {
            errors = errors.saturating_add(1);
            if errors.is_power_of_two() {
                defmt::warn!("oled: SPI2 errors: {}", errors);
            }
        }
        if let Either3::Third(e) = select3(
            Timer::after(Duration::from_millis(TICK_MS)),
            SHARED.changed(),
            KEY_EDGES.receive(),
        )
        .await
        {
            edge = Some(e);
        }
    }
}
