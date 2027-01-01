//! Command streams and link notifications on every OLED panel.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod product;

use display_core::Interface;
use embassy_futures::{block_on, poll_once};
use link_service::{LINE_OUT, Snapshot};
use product::{panel, settings};
use purifier_boards::OledPanel;
use purifier_core::{FilterLife, Request};
use purifier_profiles::Model;
const MB3: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb3.expect_buffered());
const MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
const MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
const VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
const ZA1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Za1.expect_buffered());
use purifier_ui::panel::Screen;
use purifier_ui::panel::{Effect, ProductPanel, status};
use purifier_ui::{
    NetUi, Note, Overlay, SecondaryReading,
    screens::{BrightnessView, ModeView},
};

#[derive(Default)]
struct Trace {
    // true for a data transfer, false for a command
    packets: std::cell::RefCell<Vec<(bool, Vec<u8>)>>,
    fail: std::cell::Cell<bool>,
    stalled: std::cell::Cell<bool>,
}

struct Bus<'a>(&'a Trace);

impl Interface for Bus<'_> {
    type Error = ();
    async fn command(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.packets.borrow_mut().push((false, bytes.to_vec()));
        Ok(())
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        std::future::poll_fn(|_| {
            if self.0.stalled.get() {
                std::task::Poll::Pending
            } else {
                std::task::Poll::Ready(())
            }
        })
        .await;
        if self.0.fail.get() {
            return Err(());
        }
        self.0.packets.borrow_mut().push((true, bytes.to_vec()));
        Ok(())
    }
}

use purifier_boards::DisplayWiring;
use purifier_profiles::boards::display::DisplayStartup;
use purifier_profiles::wire::Product;

const fn startup_contract(product: &Product) -> DisplayStartup {
    let Some(schematic) = product.model.hardware().board().schematic() else {
        panic!("OLED test product requires a schematic");
    };
    let Some(startup) = schematic.display_startup else {
        panic!("OLED test product requires a fitted display");
    };
    startup
}

macro_rules! check_display {
    ($check:ident, $board:ident $(, $arg:expr)*) => {
        $check::<OledPanel<{ startup_contract(&$board).sequence as u8 }>>(&$board $(, $arg)*)
    };
}

#[test]
fn each_panel_starts_with_its_own_commands_and_one_visible_frame() {
    check_display!(startup, MB3, 114, [0x15, 0, 63], [0x75, 0, 95]);
    check_display!(startup, MEB1, 18, [0x15, 0, 63], [0x75, 0, 95]);
    check_display!(startup, MB5, 18, [0x15, 0, 63], [0x75, 0, 95]);
    check_display!(startup, VB4, 18, [0x15, 0, 63], [0x75, 0, 95]);
    check_display!(startup, ZA1, 25, [0x21, 16, 79], [0x22, 0, 95]);
}

fn startup<W: DisplayWiring>(
    product: &'static Product,
    startup: usize,
    columns: [u8; 3],
    rows: [u8; 3],
) {
    let trace = Trace::default();
    let mut bus = W::attach(Bus(&trace));
    let mut panel = panel(product);
    let mut output = Screen::new();
    assert_eq!(
        startup_contract(product).reset_ms,
        if startup == 114 { (1, 10) } else { (10, 20) }
    );
    let mut st = status(settings());
    st.pm25 = Some(37);
    block_on(output.tick(&mut bus, &mut panel.snapshot(st), || 0)).unwrap();
    let packets = trace.packets.borrow();
    if startup == 114 {
        assert_eq!(packets[0], (false, vec![0xae]));
        assert_eq!(packets[5], (false, vec![0xa0, 0x42]));
        assert_eq!(packets[11], (false, vec![0xb3, 0xf0]));
        assert_eq!(packets[15], (false, vec![0xb9]));
        assert_eq!(packets[16], (false, columns.to_vec()));
        assert_eq!(packets[17], (false, rows.to_vec()));
        for packet in &packets[18..114] {
            assert_eq!(packet, &(true, vec![0; 64]));
        }
        assert_eq!(packets[117], (false, vec![0x81, 0x80]));
        assert_eq!(packets[118], (false, vec![0xaf]));
    } else if startup == 25 {
        assert_eq!(
            packets[..25]
                .iter()
                .filter(|(data, _)| !data)
                .map(|(_, b)| b.len())
                .sum::<usize>(),
            45
        );
        assert_eq!(packets[23], (true, vec![0; 6144]));
        assert_eq!(packets[24], (false, vec![0xaf]));
        assert_eq!(
            panel.ui().profile().next_mode(ModeView::Sleep),
            ModeView::Favorite(0)
        );
    } else {
        assert_eq!(
            packets[5].1[0],
            if product.wire.model == "zhimi.airp.meb1" {
                0xa2
            } else {
                0xa0
            }
        );
        assert_eq!(packets[17], (false, vec![0xcb]));
        assert_eq!(
            panel.ui().profile().next_mode(ModeView::Sleep),
            ModeView::Level(1)
        );
    }
    assert_eq!(packets[startup], (false, columns.to_vec()));
    assert_eq!(packets[startup + 1], (false, rows.to_vec()));
    let (data, frame) = &packets[startup + 2];
    assert!(*data && frame.len() == 6144 && frame.iter().any(|b| *b != 0));
    let expected = frame.clone();
    let before = packets.len();
    drop(packets);
    block_on(output.tick(&mut bus, &mut panel.snapshot(st), || 100)).unwrap();
    assert_eq!(before, trace.packets.borrow().len());
    st.powered = false;
    block_on(output.tick(&mut bus, &mut panel.snapshot(st), || 200)).unwrap();
    assert_eq!(trace.packets.borrow().last(), Some(&(false, vec![0xae])));
    st.powered = true;
    block_on(output.tick(&mut bus, &mut panel.snapshot(st), || 300)).unwrap();
    assert_eq!(trace.packets.borrow()[before + 3], (true, expected));
    for (time, level, contrast) in [
        (400, BrightnessView::Dim, [0x10, 0x40, 0x10, 0x50]),
        (500, BrightnessView::Bright, [0x80, 0xff, 0x80, 0xff]),
    ] {
        let before = trace.packets.borrow().len();
        st.brightness = level;
        block_on(output.tick(&mut bus, &mut panel.snapshot(st), || time)).unwrap();
        let expected = match startup {
            114 => vec![vec![0x81, contrast[0]], vec![0xaf]],
            25 => vec![vec![0xaf], vec![0x81, contrast[3]], vec![0xa4]],
            _ if product.wire.model == MEB1.wire.model => vec![vec![0xaf], vec![0x81, contrast[1]]],
            _ => vec![vec![0xaf], vec![0x81, contrast[2]]],
        };
        assert_eq!(
            trace.packets.borrow()[before..],
            expected
                .into_iter()
                .map(|cmd| (false, cmd))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_pending_pixel_transfer_cannot_own_the_controls() {
    check_display!(slow_transfer, MB3, 1, 50);
    check_display!(slow_transfer, MEB1, 2, 21);
    check_display!(slow_transfer, MB5, 2, 30);
    check_display!(slow_transfer, VB4, 2, 30);
    check_display!(slow_transfer, ZA1, 1, 50);
}

fn slow_transfer<W: DisplayWiring>(product: &'static Product, mode: u8, tap: u64) {
    let trace = Trace::default();
    let mut bus = W::attach(Bus(&trace));
    let mut output = Screen::new();
    let mut keys = product::KeyRig::new(product);
    let (_, mut ctl) = product::session(product, settings());
    let mut snapshot = keys.panel.snapshot(status(ctl.settings()));
    trace.stalled.set(true);
    let mut transfer = std::pin::pin!(output.tick(&mut bus, &mut snapshot, || 0));
    assert!(poll_once(transfer.as_mut()).is_pending());
    keys.sample(0, 0, &mut ctl);
    assert_eq!(keys.sample(10, mode, &mut ctl), None);
    assert_eq!(keys.sample(10 + tap, 0, &mut ctl), Some(Effect::NextMode));
    assert_eq!(ctl.settings().mode, purifier_core::Mode::Sleep);
    assert!(poll_once(transfer.as_mut()).is_pending());
    trace.stalled.set(false);
    block_on(transfer).unwrap();
}

#[test]
fn a_failed_display_is_started_again_after_a_second() {
    check_display!(recovery, MB3);
    check_display!(recovery, MEB1);
    check_display!(recovery, MB5);
    check_display!(recovery, VB4);
    check_display!(recovery, ZA1);
}

fn recovery<W: DisplayWiring>(product: &'static Product) {
    let mut panel = panel(product);
    let mut output = Screen::new();
    let st = status(settings());
    let trace = Trace::default();
    let mut bus = W::attach(Bus(&trace));
    trace.fail.set(true);
    assert!(block_on(output.tick(&mut bus, &mut panel.snapshot(st), || 0)).is_err());
    let before = trace.packets.borrow().len();
    trace.fail.set(false);
    block_on(output.tick(&mut bus, &mut panel.snapshot(st), || 999)).unwrap();
    assert_eq!(trace.packets.borrow().len(), before);
    block_on(output.tick(&mut bus, &mut panel.snapshot(st), || 1000)).unwrap();
    let recovered = &trace.packets.borrow()[before..];
    assert_eq!(recovered[0], trace.packets.borrow()[0]);
    assert!(
        recovered
            .iter()
            .any(|(d, p)| *d && p.len() == 6144 && p.iter().any(|x| *x != 0))
    );
}

#[test]
fn all_panels_render_the_selected_temperature_unit() {
    use purifier_ui::panel::TempUnit;
    for product in [&MB3, &MEB1, &MB5, &VB4, &ZA1] {
        let (mut link, ctl) = product::session(product, settings());
        let sample = Snapshot {
            temp: Some(222),
            ..Snapshot::default()
        };
        let mut panel = panel(product);
        for (now, unit, expected) in [(0, TempUnit::Fahrenheit, 72), (100, TempUnit::Celsius, 22)] {
            let fahrenheit = unit == TempUnit::Fahrenheit;
            // A raw wire projection can lag the decoded local preference.
            link.set_eeprom_values(Some(link_service::EepromValues {
                speeds: [0; 7],
                filter_max_h: 0,
                aqi_good: 0,
                app_extra: 0,
                country: 1,
                temp_unit: i32::from(!fahrenheit),
                cola: [0; 32],
                hw_version: 0,
                i2c_errors: 0,
                use_time_s: 0,
                purify_volume: 0,
                aqi_sum: 0,
                aqi_samples: 0,
            }));
            link.model_state.fahrenheit = fahrenheit;
            let st = panel.status_from_link(now, &mut link, ctl.settings(), &sample);
            assert_eq!((st.temp_unit, st.temp), (unit, Some(expected)));
        }
    }
}

#[test]
fn disconnecting_the_host_clears_the_code_and_stops_identify() {
    for product in [&MB3, &MEB1, &MB5, &VB4, &ZA1] {
        let mut panel = panel(product);
        let (mut link, mut ctl) = product::session(product, settings());
        let mut output = [0; LINE_OUT];
        let snap = Snapshot {
            temp: Some(224),
            rh: Some(556),
            pm25: Some(18),
            ..Snapshot::default()
        };
        let mut now = 0;
        for (command, shows, window, chirp) in [
            ("down get_properties 91 1", false, false, false),
            ("down set_properties 91 20 \"20\"", false, true, false),
            (
                "down set_properties 91 20 \"30,00000000000,TEST\"",
                true,
                false,
                false,
            ),
            ("down set_properties 91 21 10", true, false, true),
        ] {
            loop {
                let sent = link
                    .poll_tx(now, ctl.settings(), snap, &mut output)
                    .unwrap();
                if sent == b"get_down\r" {
                    break;
                }
                link.on_bytes(now, b"ok\r", &mut ctl);
            }
            link.on_bytes(now, format!("{command}\r").as_bytes(), &mut ctl);
            let result = link
                .poll_tx(now, ctl.settings(), snap, &mut output)
                .unwrap();
            assert!(result.starts_with(b"result 91 "));
            link.on_bytes(now, b"ok\r", &mut ctl);
            let st = panel.status_from_link(now, &mut link, ctl.settings(), &snap);
            assert!(st.matter);
            assert_eq!(st.net, NetUi::Unknown);
            assert_eq!((st.temp, st.rh, st.pm25), (Some(22), Some(56), Some(18)));
            assert_eq!(panel.ui().qr_shown(now), shows);
            assert_eq!(panel.ui().window_left(now).is_some(), window);
            assert_eq!(panel.take_chirp(), chirp);
            assert!(!panel.take_chirp());
            now += 200;
        }
        assert!(panel.ui().identifying(now));
        now += 3000;
        let _ = link.poll_tx(now, ctl.settings(), snap, &mut output);
        let st = panel.status_from_link(now, &mut link, ctl.settings(), &snap);
        assert!(!st.matter);
        assert!(!panel.ui().qr_shown(now));
        assert!(!panel.ui().identifying(now));
    }
}

#[test]
fn identify_remains_audible_without_a_display() {
    use purifier_profiles::{catalogue, wire::Product};

    static APPLIANCE: catalogue::Product = catalogue::Product {
        ui: catalogue::Ui::None,
        ..*Model::Mb3.expect_buffered().product()
    };
    static CONTROL: Product = APPLIANCE.control(Model::Mb3.expect_buffered());
    let mut panel = panel(&CONTROL);
    let (mut link, mut ctl) = product::session(&CONTROL, settings());
    let mut output = [0; LINE_OUT];
    let snap = Snapshot::default();
    for (now, command, chirp) in [
        (0, "down get_properties 91 1", false),
        (200, "down set_properties 91 20 \"20\"", false),
        (400, "down set_properties 91 21 10", true),
        (600, "down set_properties 91 21 0", false),
    ] {
        loop {
            let tx = link
                .poll_tx(now, ctl.settings(), snap, &mut output)
                .unwrap();
            if tx == b"get_down\r" {
                break;
            }
            link.on_bytes(now, b"ok\r", &mut ctl);
        }
        link.on_bytes(now, format!("{command}\r").as_bytes(), &mut ctl);
        let result = link
            .poll_tx(now, ctl.settings(), snap, &mut output)
            .unwrap();
        assert!(result.starts_with(b"result 91 "));
        link.on_bytes(now, b"ok\r", &mut ctl);
        panel.service_requests(now, &mut link);
        assert_eq!(panel.take_chirp(), chirp);
        assert!(!panel.take_chirp());
    }
    assert!(!panel.has_display());
}

#[test]
fn power_on_at_the_unit_shows_the_filter_once_and_the_network_does_not() {
    let (mut link, mut ctl) = product::session(&VB4, settings());
    let mut panel = panel(&VB4);
    let known = Snapshot {
        filter: Some(FilterLife {
            life_pct: 79,
            used_hours: 1517,
        }),
        ..Snapshot::default()
    };
    let filter = Some(Overlay::Note(Note::FilterLife(79)));
    let mut step = |now, panel: &mut ProductPanel, settings, snap: &Snapshot| {
        panel.status_from_link(now, &mut link, settings, snap);
        panel.ui().overlay(now)
    };
    // At start, as soon as the tag has been read.
    assert_eq!(
        step(0, &mut panel, ctl.settings(), &Snapshot::default()),
        None
    );
    assert_eq!(step(100, &mut panel, ctl.settings(), &known), filter);
    assert_eq!(step(4_000, &mut panel, ctl.settings(), &known), None);
    // Off and on over the network.
    for (now, on) in [(5_000, false), (6_000, true)] {
        ctl.apply(Request::SetPower(on)).unwrap();
        assert_eq!(step(now, &mut panel, ctl.settings(), &known), None);
    }
    // Off and on with the key.
    let (mut other, _) = product::session(&VB4, settings());
    for (now, on, shown) in [(7_000, false, None), (8_000, true, filter)] {
        ctl.apply(Request::SetPower(on)).unwrap();
        panel.feedback(now, Effect::SetPower(on), &mut other);
        assert_eq!(step(now, &mut panel, ctl.settings(), &known), shown);
    }
}

#[test]
fn the_status_has_the_functions_the_second_reading_and_the_grille() {
    use SecondaryReading::{Coarse, Pm10, Tvoc};
    for (product, coarse, gas, pm10, expected) in [
        (&MEB1, Some(30), None, Some(34), Some(Coarse(30))),
        (&MB5, None, None, Some(34), Some(Pm10(34))),
        (&VB4, Some(30), None, None, Some(Coarse(30))),
        (&VB4, None, None, Some(0), Some(Pm10(0))),
        (&VB4, None, None, None, None),
        (&ZA1, Some(39), Some(61), None, Some(Coarse(39))),
        (&ZA1, None, Some(61), Some(35), Some(Tvoc(61))),
        (&ZA1, None, None, Some(35), Some(Pm10(35))),
    ] {
        let (mut link, ctl) = product::session(product, settings());
        link.model_state.coarse = coarse;
        link.model_state.gas = gas;
        link.model_state.grille_open = true;
        (
            link.model_state.ionizer,
            link.model_state.plasma.on,
            link.model_state.uv,
        ) = (true, true, true);
        let snapshot = Snapshot {
            display_pm10: pm10,
            ..Snapshot::default()
        };
        let st = panel(product).status_from_link(0, &mut link, ctl.settings(), &snapshot);
        assert_eq!(st.secondary, expected);
        assert!(st.cover_open && !st.door_open);
        let (elite, four) = (
            product.wire.model == "zhimi.airp.meb1",
            product.wire.model.ends_with("b5") || product.wire.model.ends_with("vb4"),
        );
        assert_eq!(
            (st.functions.ionizer, st.functions.plasma, st.functions.uv),
            (four, elite, elite)
        );
    }
}
