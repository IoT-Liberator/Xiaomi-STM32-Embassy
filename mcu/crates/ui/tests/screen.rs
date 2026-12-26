//! Exercise the real renderer and scheduling against a transport spy.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use display_core::{Brightness, Framebuffer, Panel, Window};
use embassy_futures::block_on;
use purifier_ui::panel::Screen;
use purifier_ui::{
    NetUi, Status, Ui,
    screens::{BrightnessView, Functions, ModeView, TempUnit},
};

fn status() -> Status {
    Status {
        powered: true,
        mode: ModeView::Auto,
        pm25: Some(12),
        temp: Some(22),
        temp_unit: TempUnit::Celsius,
        rh: Some(45),
        net: NetUi::Online,
        child_lock: false,
        door_open: false,
        cover_open: false,
        functions: Functions::default(),
        second: None,
        fault: None,
        update: None,
        brightness: BrightnessView::Bright,
        sound: true,
        matter: true,
        original: false,
    }
}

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
        block_on(screen.tick(self, Some(st), || now, 1_000, |_, _, _| {}))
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
    let mut screen = Screen::new(Ui::new());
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
        let mut screen = Screen::new(Ui::new());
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
    let mut screen = Screen::new(Ui::new());
    let mut panel = Spy::default();
    let mut st = status();
    panel.tick(&mut screen, &st, 0).unwrap();
    st.pm25 = Some(91);
    panel.fail = Some(Frame);
    let time = core::cell::Cell::new(100);
    let result = block_on(screen.tick(
        &mut panel,
        Some(&st),
        || time.replace(150),
        1000,
        |_, _, _| {},
    ));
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
    let mut screen = Screen::new(Ui::new());
    let mut panel = Spy {
        fail: Some(Init),
        ..Spy::default()
    };
    let mut st = status();
    screen.ui.show_qr("TEST", "00000000000", 60, 0).unwrap();
    assert_eq!(panel.tick(&mut screen, &st, 0), Err(Init));
    st.door_open = true;
    panel.tick(&mut screen, &st, 10).unwrap();
    st.door_open = false;
    panel.tick(&mut screen, &st, 1000).unwrap();
    assert!(!screen.ui.qr_shown(1000));
}

#[test]
fn the_latest_status_persists_but_transient_requests_are_taken_once() {
    use embassy_futures::poll_once;
    use embassy_sync::blocking_mutex::raw::NoopRawMutex;
    use purifier_ui::panel::Mailbox;
    use purifier_ui::{Note, Overlay};

    let inbox = Mailbox::<&str, NoopRawMutex>::new();
    let mut ui = Ui::new();
    let st = status();
    inbox.publish(st);
    assert!(poll_once(inbox.changed()).is_ready());
    inbox.publish(st);
    assert!(poll_once(inbox.changed()).is_pending());
    inbox.identify(3);
    inbox.note(Note::ChildLock);
    inbox.input();
    inbox.qr("show");
    inbox.qr("hide");
    let mut delivered = Vec::new();
    assert_eq!(
        inbox.apply(&mut ui, 100, |_, request| delivered.push(request)),
        Some(st)
    );
    assert!(ui.identifying(101));
    assert_eq!(ui.overlay(101), Some(Overlay::Note(Note::ChildLock)));
    ui.clear();
    assert_eq!(
        inbox.apply(&mut ui, 200, |_, request| delivered.push(request)),
        Some(st)
    );
    assert_eq!(ui.overlay(201), None);
    assert_eq!(delivered, ["hide"]);
    assert!(!ui.identifying(3100));
}
