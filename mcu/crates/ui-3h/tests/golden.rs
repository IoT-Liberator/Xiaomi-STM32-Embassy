//! Every screen against its golden PNG in `sim/golden/ui/`, pixel for pixel. The same
//! files are the reference for the firmware frames captured in the simulation (sim/cortexsim/tests/display.rs).
//!
//! `UI_GOLDEN_UPDATE=1 cargo test -p ui-3h --test golden` rewrites the goldens; review the
//! images before committing them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod png;

use std::path::PathBuf;

use drv_ssd1327::{Brightness, Framebuffer, HEIGHT, WIDTH};
use ui_3h::assets::RING_STEPS;
use ui_3h::screens::{BrightnessView, ModeView};
use ui_3h::{ConfirmAction, HoldAction, NetUi, Note, Overlay, Status, Ui};

/// Time of every scene: before the first burn-in shift, panel awake.
const T0: u64 = 20_000;

/// Payload and code of the pairing scenes (the example from the specification).
pub const PAYLOAD: &str = "MT:Y.K9042C00KA0648G00";
pub const MANUAL: &str = "34970112332";

fn base() -> Status {
    Status {
        powered: true,
        mode: ModeView::Auto,
        pm25: Some(12),
        temp: Some(22),
        temp_unit: ui_3h::screens::TempUnit::Celsius,
        rh: Some(45),
        net: NetUi::Online,
        child_lock: false,
        door_open: false,
        fault: None,
        update: None,
        brightness: BrightnessView::Bright,
        sound: true,
        matter: true,
    }
}

fn hold(action: HoldAction, frac: f32, countdown: Option<u8>) -> Overlay {
    Overlay::Hold {
        action,
        steps: (f32::from(RING_STEPS) * frac) as u16,
        countdown,
    }
}

enum Extra {
    None,
    Overlay(Overlay),
    Qr(&'static str, &'static str, bool),
    /// A window without a code, seconds.
    Window(u32),
    Boot,
}

fn scenes() -> Vec<(&'static str, Status, Extra)> {
    let b = base();
    let with = |f: &dyn Fn(&mut Status)| {
        let mut s = base();
        f(&mut s);
        s
    };
    let o = |ov| Extra::Overlay(ov);
    vec![
        ("main_pm12", b, Extra::None),
        ("main_pm60", with(&|s| s.pm25 = Some(60)), Extra::None),
        ("main_pm130", with(&|s| s.pm25 = Some(130)), Extra::None),
        ("main_pm300", with(&|s| s.pm25 = Some(300)), Extra::None),
        ("main_pm1200", with(&|s| s.pm25 = Some(1200)), Extra::None),
        (
            "main_no_reading",
            with(&|s| {
                s.pm25 = None;
                s.temp = None;
                s.rh = None
            }),
            Extra::None,
        ),
        (
            "main_sleep",
            with(&|s| {
                s.mode = ModeView::Sleep;
                s.pm25 = Some(8)
            }),
            Extra::None,
        ),
        (
            "main_favorite",
            with(&|s| s.mode = ModeView::Favorite(9)),
            Extra::None,
        ),
        (
            "main_level2",
            with(&|s| s.mode = ModeView::Level(2)),
            Extra::None,
        ),
        ("main_lock", with(&|s| s.child_lock = true), Extra::None),
        ("main_window", b, Extra::Window(895)),
        ("main_window_300", b, Extra::Window(300)),
        (
            "main_window_lock_bare",
            with(&|s| {
                s.child_lock = true;
                s.temp = None;
                s.rh = None
            }),
            Extra::Window(42),
        ),
        (
            "main_cold",
            with(&|s| {
                s.temp = Some(-5);
                s.rh = Some(100)
            }),
            Extra::None,
        ),
        (
            "main_fahrenheit",
            with(&|s| {
                s.temp = Some(72);
                s.temp_unit = ui_3h::screens::TempUnit::Fahrenheit;
            }),
            Extra::None,
        ),
        ("net_local", with(&|s| s.net = NetUi::Local), Extra::None),
        (
            "net_unprovisioned",
            with(&|s| s.net = NetUi::Unprovisioned),
            Extra::None,
        ),
        (
            "net_connecting",
            with(&|s| s.net = NetUi::Connecting),
            Extra::None,
        ),
        ("mode_sleep", b, o(Overlay::ModeList(ModeView::Sleep))),
        ("mode_auto", b, o(Overlay::ModeList(ModeView::Auto))),
        (
            "mode_favorite",
            b,
            o(Overlay::ModeList(ModeView::Favorite(5))),
        ),
        (
            "brightness_bright",
            b,
            o(Overlay::Brightness(BrightnessView::Bright)),
        ),
        (
            "brightness_dim",
            b,
            o(Overlay::Brightness(BrightnessView::Dim)),
        ),
        (
            "brightness_off",
            b,
            o(Overlay::Brightness(BrightnessView::Off)),
        ),
        (
            "hold_power_off",
            b,
            o(hold(HoldAction::PowerOff, 0.6, None)),
        ),
        ("hold_power_on", b, o(hold(HoldAction::PowerOn, 0.25, None))),
        (
            "hold_sound_off",
            b,
            o(hold(
                HoldAction::Sound {
                    on: false,
                    more: true,
                },
                0.4,
                None,
            )),
        ),
        (
            "hold_sound_on_miio",
            b,
            o(hold(
                HoldAction::Sound {
                    on: true,
                    more: false,
                },
                0.4,
                None,
            )),
        ),
        (
            "hold_matter_code",
            b,
            o(hold(HoldAction::MatterCode, 0.8, None)),
        ),
        (
            "hold_pairing",
            b,
            o(hold(HoldAction::Pairing { unlock: false }, 0.7, None)),
        ),
        (
            "hold_unlock_pairing",
            b,
            o(hold(HoldAction::Pairing { unlock: true }, 0.8, None)),
        ),
        (
            "hold_network_reset",
            b,
            o(hold(HoldAction::NetworkReset { unlock: false }, 0.7, None)),
        ),
        (
            "hold_factory_reset",
            b,
            o(hold(HoldAction::FactoryReset { miio: false }, 0.5, Some(7))),
        ),
        (
            "hold_reset_filter",
            b,
            o(hold(HoldAction::ResetFilter, 0.6, None)),
        ),
        (
            "hold_restart_fan",
            b,
            o(hold(HoldAction::RestartFan, 0.9, None)),
        ),
        ("hold_empty", b, o(hold(HoldAction::PowerOff, 0.0, None))),
        ("hold_full", b, o(hold(HoldAction::PowerOff, 1.0, None))),
        (
            "confirm_filter",
            b,
            o(Overlay::Confirm {
                action: ConfirmAction::ResetFilter,
                secs_left: 5,
            }),
        ),
        (
            "confirm_restart",
            b,
            o(Overlay::Confirm {
                action: ConfirmAction::RestartFan,
                secs_left: 3,
            }),
        ),
        ("note_cancelled", b, o(Overlay::Note(Note::Cancelled))),
        (
            "note_sound_off",
            b,
            o(Overlay::Note(Note::Sound { on: false })),
        ),
        ("note_child_lock", b, o(Overlay::Note(Note::ChildLock))),
        ("note_no_slot", b, o(Overlay::Note(Note::NoControllerSlot))),
        ("note_resetting", b, o(Overlay::Note(Note::Resetting))),
        ("filter_life", b, o(Overlay::Note(Note::FilterLife(100)))),
        ("filter_unknown", b, o(Overlay::Note(Note::FilterUnknown))),
        ("door", with(&|s| s.door_open = true), Extra::None),
        ("fault", with(&|s| s.fault = Some(1)), Extra::None),
        ("update", with(&|s| s.update = Some(Some(42))), Extra::None),
        (
            "update_unknown",
            with(&|s| s.net = NetUi::Updating),
            Extra::None,
        ),
        ("boot", b, Extra::Boot),
        ("qr_pairing", b, Extra::Qr(PAYLOAD, MANUAL, false)),
        ("qr_code", b, Extra::Qr(PAYLOAD, MANUAL, true)),
        (
            "qr_v2",
            b,
            Extra::Qr("MT:Y.K9042C00KA0648G00ABCDEFGHIJ", MANUAL, false),
        ),
        (
            "qr_code21",
            b,
            Extra::Qr(PAYLOAD, "123456789012345678901", true),
        ),
    ]
}

/// Render one scene: (frame, brightness).
fn render(st: &Status, extra: &Extra) -> (Framebuffer, Brightness) {
    let mut ui = Ui::new();
    let mut fb = Framebuffer::new();
    match extra {
        Extra::None => {}
        Extra::Overlay(o) => ui.show(*o, T0),
        Extra::Qr(p, m, page) => {
            ui.show_qr(p, m, 300, T0).unwrap();
            if *page {
                ui.toggle_qr_page();
            }
        }
        Extra::Window(secs) => ui.show_window(*secs, T0),
        Extra::Boot => ui.boot(T0),
    }
    ui.input(T0);
    let f = ui.render(T0, st, &mut fb);
    (fb, f.brightness)
}

fn to_gray8(fb: &Framebuffer) -> Vec<u8> {
    let mut v = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            v.push(fb.get(x, y).unwrap() * 17);
        }
    }
    v
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../sim/golden/ui")
}

#[test]
fn every_screen_matches_its_golden() {
    let update = std::env::var_os("UI_GOLDEN_UPDATE").is_some();
    let dir = golden_dir();
    let mut failures = Vec::new();
    for (name, st, extra) in scenes() {
        let (fb, brightness) = render(&st, &extra);
        assert_ne!(brightness, Brightness::Off, "{name}: panel dark");
        let pixels = to_gray8(&fb);
        let path = dir.join(format!("{name}.png"));
        if update {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                &path,
                png::encode(u32::from(WIDTH), u32::from(HEIGHT), &pixels),
            )
            .unwrap();
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            failures.push(format!("{name}: no golden"));
            continue;
        };
        let (w, h, golden) =
            png::decode(&bytes).unwrap_or_else(|| panic!("{name}: unreadable golden"));
        assert_eq!((w, h), (u32::from(WIDTH), u32::from(HEIGHT)));
        let diff = golden.iter().zip(&pixels).filter(|(a, b)| a != b).count();
        if diff != 0 {
            failures.push(format!("{name}: {diff} pixels differ"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_golden_set_has_no_stray_files() {
    if std::env::var_os("UI_GOLDEN_UPDATE").is_some() {
        return;
    }
    let names: Vec<String> = scenes()
        .iter()
        .map(|(n, _, _)| format!("{n}.png"))
        .collect();
    for entry in std::fs::read_dir(golden_dir()).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        assert!(names.contains(&file), "golden {file} has no scene");
    }
}

#[test]
fn png_round_trips() {
    let pixels: Vec<u8> = (0..(128 * 96)).map(|i| (i % 251) as u8).collect();
    let bytes = png::encode(128, 96, &pixels);
    assert_eq!(png::decode(&bytes), Some((128, 96, pixels)));
}
