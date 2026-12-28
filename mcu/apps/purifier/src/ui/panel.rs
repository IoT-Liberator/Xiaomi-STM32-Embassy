//! 3H front panel. `run_panel` dispatches button and touch edges even while
//! the OLED is offline. `PANEL_EFFECTS` carries actions such as RestartFan
//! to `apply_panel` in ui/effects.rs. The control task publishes the
//! status to draw through the mailbox.
//!
//! Every [`TICK_MS`], or sooner when something is published, the task renders the top layer
//! into its frame and sends the frame only when it changed (a hash of the bytes). Brightness
//! follows the UI: the panel goes off before a dark frame and comes on after a fresh one.
//!
//! A transfer error sets the panel up again after a pause, so a missing or failing panel
//! cannot hold the task in a tight loop.
use drv_ssd1327::Ssd1327;
use embassy_futures::select::{Either3, select3};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Timer};
use link_service::QrRequest;
use purifier_ui::keys::{Effect, Key, Panel};
use purifier_ui::panel::{Mailbox, Screen};
use purifier_ui::{Edge, Note, Status, Ui};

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

async fn reset(pin: &mut embassy_stm32::gpio::Output<'static>) {
    pin.set_low();
    Timer::after(Duration::from_millis(purifier_boards::OLED_RESET_MS)).await;
    pin.set_high();
    Timer::after(Duration::from_millis(purifier_boards::OLED_RESET_WAIT_MS)).await;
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
pub async fn panel_task(
    oled: purifier_boards::Oled,
    mut rst: embassy_stm32::gpio::Output<'static>,
) {
    reset(&mut rst).await;
    let mut panel = Ssd1327::new(oled);
    let mut screen = Screen::new(Ui::with_profile(purifier_ui::Profile::THREE_H));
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
                    purifier_boards::retained_state::note_step(
                        purifier_boards::retained_state::step::DISPLAY,
                    );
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
