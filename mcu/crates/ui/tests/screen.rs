//! Exercise the real renderer and scheduling against a transport spy.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use display_core::{Brightness, Framebuffer, Panel, Window};
use embassy_futures::block_on;
use purifier_profiles::Model;
use purifier_ui::panel::Screen;
use purifier_ui::{Status, screens::BrightnessView};
mod product;
const MB3: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb3.expect_buffered());

#[path = "../fixtures/online.rs"]
mod online;
use online::status;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Init,
    Frame,
    Level(Brightness),
}
use Operation::{Frame, Init, Level};

#[derive(Default)]
struct Spy {
    operations: Vec<Operation>,
    fail: Option<Operation>,
    shown: Vec<u8>,
    /// For each transfer, whether it was the whole frame.
    sizes: Vec<bool>,
}

impl Spy {
    fn record(&mut self, op: Operation) -> Result<(), Operation> {
        self.operations.push(op);
        if self.fail == Some(op) {
            self.fail = None;
            Err(op)
        } else {
            Ok(())
        }
    }

    fn tick(&mut self, screen: &mut Screen, st: &Status, now: u64) -> Result<(), Operation> {
        block_on(screen.tick(self, &mut product::panel(&MB3).snapshot(*st), || now))
    }
}

impl Panel for Spy {
    type Error = Operation;
    async fn initialize(&mut self, _: &mut Framebuffer) -> Result<(), Self::Error> {
        self.record(Init)
    }
    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error> {
        // Only whole rows are sent, and what the panel then holds is the frame.
        assert_eq!(area.columns(), [0, 63]);
        let [first, last] = area.rows().map(usize::from);
        let rows = first * 64..(last + 1) * 64;
        self.shown.resize(6144, 0xff);
        self.shown[rows.clone()].copy_from_slice(&frame.bytes()[rows]);
        assert_eq!(self.shown, frame.bytes());
        self.sizes.push(area == Window::FULL);
        assert!(frame.bytes().iter().any(|b| *b != 0));
        self.record(Frame)
    }
    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error> {
        self.record(Level(level))
    }
}

#[test]
fn an_unchanged_picture_is_not_sent_and_a_dark_panel_gets_it_before_the_light() {
    use Brightness::{Bright, Dim, Off};
    let mut screen = Screen::new();
    let mut panel = Spy::default();
    let mut st = status();
    panel.tick(&mut screen, &st, 0).unwrap();
    panel.tick(&mut screen, &st, 100).unwrap();
    st.brightness = BrightnessView::Dim;
    panel.tick(&mut screen, &st, 200).unwrap();
    st.powered = false;
    panel.tick(&mut screen, &st, 300).unwrap();
    st.powered = true;
    panel.tick(&mut screen, &st, 400).unwrap();
    st.pm25 = Some(80);
    panel.tick(&mut screen, &st, 500).unwrap();
    assert_eq!(
        panel.operations,
        [
            Init,
            Frame,
            Level(Bright),
            Level(Bright),
            Level(Dim),
            Level(Off),
            Frame,
            Level(Dim),
            Frame,
            Level(Dim)
        ]
    );
    // The first picture, the one after dark, and the rows of a new reading.
    assert_eq!(panel.sizes, [true, true, false]);
}

#[test]
fn each_failure_restarts_with_init_and_a_full_frame() {
    for fail in [Init, Frame, Level(Brightness::Bright)] {
        let mut screen = Screen::new();
        let mut panel = Spy {
            fail: Some(fail),
            ..Spy::default()
        };
        let st = status();
        assert_eq!(panel.tick(&mut screen, &st, 0), Err(fail));
        assert_eq!(panel.operations.last(), Some(&fail));
        panel.operations.clear();
        panel.tick(&mut screen, &st, 999).unwrap();
        assert!(panel.operations.is_empty());
        panel.tick(&mut screen, &st, 1000).unwrap();
        assert_eq!(panel.operations, [Init, Frame, Level(Brightness::Bright)]);
    }
}

#[test]
fn the_pause_after_an_error_starts_at_the_end_of_the_transfer() {
    let mut screen = Screen::new();
    let mut panel = Spy::default();
    let mut st = status();
    panel.tick(&mut screen, &st, 0).unwrap();
    st.pm25 = Some(91);
    panel.fail = Some(Frame);
    let time = core::cell::Cell::new(100);
    let result = block_on(
        screen.tick(&mut panel, &mut product::panel(&MB3).snapshot(st), || {
            time.replace(150)
        }),
    );
    assert_eq!(result, Err(Frame));
    panel.operations.clear();
    st.pm25 = Some(12);
    panel.tick(&mut screen, &st, 1149).unwrap();
    assert!(panel.operations.is_empty());
    panel.tick(&mut screen, &st, 1150).unwrap();
    assert_eq!(panel.operations, [Init, Frame, Level(Brightness::Bright)]);
}

#[test]
fn a_door_opened_while_the_display_is_dead_removes_the_code() {
    let mut screen = Screen::new();
    let mut panel = Spy {
        fail: Some(Init),
        ..Spy::default()
    };
    let mut state = product::panel(&MB3);
    state.ui().show_qr("TEST", "00000000000", 60, 0).unwrap();
    let (mut link, ctl) = product::session(&MB3, product::settings());
    for (now, door_open) in [(0, false), (10, true), (1000, false)] {
        let snap = link_service::Snapshot {
            door_open,
            ..link_service::Snapshot::default()
        };
        let st = state.status_from_link(now, &mut link, ctl.settings(), &snap);
        let sent = block_on(screen.tick(&mut panel, &mut state.snapshot(st), || now));
        assert_eq!(sent.is_err(), now == 0);
    }
    assert!(!state.ui().qr_shown(1000));
}

#[test]
fn the_latest_snapshot_replaces_a_pending_picture_without_replaying_requests() {
    use embassy_futures::poll_once;
    use embassy_sync::{blocking_mutex::raw::NoopRawMutex, signal::Signal};
    use purifier_ui::{Note, Overlay};

    let inbox = Signal::<NoopRawMutex, _>::new();
    let mut state = product::panel(&MB3);
    let st = status();
    assert!(poll_once(inbox.wait()).is_pending());
    state.ui().show_qr("TEST", "00000000000", 60, 0).unwrap();
    inbox.signal(state.snapshot(st));
    state.ui().input(100);
    state.ui().hide_qr();
    state.ui().identify(3, 100);
    state.ui().show(Overlay::Note(Note::ChildLock), 100);
    inbox.signal(state.snapshot(st));
    let mut update = block_on(inbox.wait());
    assert!(poll_once(inbox.wait()).is_pending());
    let mut panel = Spy::default();
    let mut screen = Screen::new();
    block_on(screen.tick(&mut panel, &mut update, || 101)).unwrap();
    let mut expected = Framebuffer::new();
    state.ui().render(101, &st, &mut expected);
    assert_eq!(panel.shown, expected.bytes());
    assert!(!state.ui().qr_shown(101));
    assert!(state.ui().identifying(101));
    assert_eq!(
        state.ui().overlay(101),
        Some(Overlay::Note(Note::ChildLock))
    );
    state.ui().clear();
    assert_eq!(state.ui().overlay(201), None);
    assert!(!state.ui().identifying(3100));
}

#[test]
fn the_logo_waits_from_transfer_completion_without_delaying_other_layers() {
    const MB5: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
    const MEB1: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
    const VB4: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
    const ZA1: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Za1.expect_buffered());
    use purifier_ui::{Note, Overlay};

    for profile in [&MB3, &MEB1, &MB5, &VB4, &ZA1] {
        let mut screen = Screen::new();
        let mut panel = Spy::default();
        let mut state = product::panel(profile);
        state.ui().boot(0);
        let st = status();
        let time = core::cell::Cell::new(100);
        block_on(screen.tick(&mut panel, &mut state.snapshot(st), || time.replace(142))).unwrap();
        panel.operations.clear();
        for now in [150, 200, 241] {
            block_on(screen.tick(&mut panel, &mut state.snapshot(st), || now)).unwrap();
            assert!(panel.operations.is_empty(), "redrew the animation at {now}");
        }
        block_on(screen.tick(&mut panel, &mut state.snapshot(st), || 242)).unwrap();
        assert_eq!(panel.operations, [Frame, Level(Brightness::Bright)]);

        // A delayed animation cannot delay an alert, pairing, an update, a
        // key acknowledgement, or Identify. Returning to the logo is immediate.
        for change in 0..6 {
            let at = 250 + change * 10;
            let mut active = st;
            match change {
                0 => active.door_open = true,
                1 => active.fault = Some(1),
                2 => active.update = Some(Some(25)),
                3 => state.ui().show_qr("TEST", "00000000000", 60, at).unwrap(),
                4 => state.ui().show(Overlay::Note(Note::ChildLock), at),
                _ => state.ui().identify(2, at),
            }
            panel.operations.clear();
            block_on(screen.tick(&mut panel, &mut state.snapshot(active), || at)).unwrap();
            assert!(
                panel.operations.contains(&Frame),
                "deferred change {change}"
            );
            state.ui().clear();
            state.ui().hide_qr();
            state.ui().identify(0, at + 1);
            panel.operations.clear();
            block_on(screen.tick(&mut panel, &mut state.snapshot(st), || at + 1)).unwrap();
            assert!(
                panel.operations.contains(&Frame),
                "deferred return {change}"
            );
        }
        block_on(screen.tick(&mut panel, &mut state.snapshot(st), || 3399)).unwrap();
        panel.operations.clear();
        block_on(screen.tick(&mut panel, &mut state.snapshot(st), || 3400)).unwrap();
        assert!(
            panel.operations.contains(&Frame),
            "boot extended past its end"
        );
    }
}
