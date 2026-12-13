//! Layer stack, brightness, timers and text coverage.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

use drv_ssd1327::{Brightness, Framebuffer};
use proptest::prelude::*;
use ui_3h::assets::{self as a, RING_STEPS};
use ui_3h::fmt::{Buf, mm_ss};
use ui_3h::qr::Qr;
use ui_3h::ring::steps_for;
use ui_3h::screens::{BrightnessView, ModeView, NetIcon};
use ui_3h::ui::{
    IDENTIFY_BLINK_MS, IDENTIFY_MAX_S, IDLE_DIM_MS, QR_MAX_S, SHIFT_MS, WAKE_MS, net_icon,
};
use ui_3h::{ConfirmAction, HoldAction, NetUi, Note, Overlay, QrRefused, Status, Ui};

const PAYLOAD: &str = "MT:Y.K9042C00KA0648G00";
const MANUAL: &str = "34970112332";

fn st() -> Status {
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

fn frame(ui: &mut Ui, now: u64, s: &Status) -> (Framebuffer, Brightness) {
    let mut fb = Framebuffer::new();
    let f = ui.render(now, s, &mut fb);
    (fb, f.brightness)
}

fn same(a: &Framebuffer, b: &Framebuffer) -> bool {
    a.bytes() == b.bytes()
}

#[test]
fn every_string_drawn_has_its_glyphs() {
    let holds = [
        HoldAction::PowerOn,
        HoldAction::PowerOff,
        HoldAction::Sound {
            on: true,
            more: true,
        },
        HoldAction::Sound {
            on: false,
            more: true,
        },
        HoldAction::Sound {
            on: true,
            more: false,
        },
        HoldAction::Sound {
            on: false,
            more: false,
        },
        HoldAction::MatterCode,
        HoldAction::Pairing { unlock: false },
        HoldAction::Pairing { unlock: true },
        HoldAction::NetworkReset { unlock: false },
        HoldAction::NetworkReset { unlock: true },
        HoldAction::FactoryReset { miio: false },
        HoldAction::FactoryReset { miio: true },
        HoldAction::ResetFilter,
        HoldAction::RestartFan,
    ];
    for h in holds {
        let (title, hint) = h.text();
        assert!(a::MEDIUM_12.covers(title), "{title}");
        assert!(a::REGULAR_8.covers(hint), "{hint}");
    }
    for c in [ConfirmAction::ResetFilter, ConfirmAction::RestartFan] {
        assert!(a::MEDIUM_13.covers(c.title()));
    }
    for m in ModeView::CYCLE {
        assert!(a::REGULAR_16.covers(m.name()) && a::LIGHT_12.covers(m.name()));
    }
    for level in 0..=14u8 {
        assert!(a::REGULAR_10.covers(ModeView::Favorite(level).label().as_str()));
    }
    for s in [
        "Filter door open",
        "Fan stopped",
        "Child lock on",
        "Cancelled",
        "Resetting\u{2026}",
        "Filter tag not read",
        "Sound on",
        "Sound off",
        "Air Purifier",
        "No free controller slot",
    ] {
        assert!(a::REGULAR_12.covers(s), "{s}");
    }
    for s in [
        "Close it to resume",
        "Fault 255",
        "Hold both 5 s to unlock",
        "Life counted by hours",
        "Keep it plugged in",
    ] {
        assert!(a::LIGHT_10.covers(s), "{s}");
    }
    for s in ["-40\u{b0}C", "100%", "15:00"] {
        assert!(a::REGULAR_9.covers(s), "{s}");
    }
    assert!(a::REGULAR_8.covers("PM2.5  \u{b5}g/m\u{b3}"));
    assert!(a::EXTRALIGHT_42.covers("0123456789--"));
}

#[test]
fn band_bar_has_hysteresis_of_three() {
    let mut ui = Ui::new();
    let mut s = st();
    let band = |ui: &mut Ui, s: &Status| {
        let (fb, _) = frame(ui, 1_000, s);
        // Lit band: 4 px high at y 65–68; the unlit ones are 2 px high at y 66–67.
        (0..4)
            .find(|i| fb.get(32 + 16 * i + 5, 65) == Some(15))
            .unwrap()
    };
    s.pm25 = Some(35);
    assert_eq!(band(&mut ui, &s), 0);
    s.pm25 = Some(36);
    assert_eq!(band(&mut ui, &s), 1);
    s.pm25 = Some(33);
    assert_eq!(band(&mut ui, &s), 1, "inside the hysteresis");
    s.pm25 = Some(32);
    assert_eq!(band(&mut ui, &s), 0);
    s.pm25 = Some(151);
    assert_eq!(band(&mut ui, &s), 3);
    s.pm25 = Some(148);
    assert_eq!(band(&mut ui, &s), 3);
    s.pm25 = Some(147);
    assert_eq!(band(&mut ui, &s), 2);
    s.pm25 = None;
    assert_eq!(band(&mut ui, &s), 2, "no reading keeps the band");
}

#[test]
fn panel_follows_setting_wake_and_idle() {
    let mut ui = Ui::new();
    let mut s = st();
    ui.input(0);
    assert_eq!(frame(&mut ui, 1_000, &s).1, Brightness::Bright);
    assert_eq!(
        frame(&mut ui, IDLE_DIM_MS, &s).1,
        Brightness::Dim,
        "idle dims"
    );
    assert!(ui.asleep(IDLE_DIM_MS, &s));
    ui.input(IDLE_DIM_MS);
    assert!(!ui.asleep(IDLE_DIM_MS, &s));
    assert_eq!(frame(&mut ui, IDLE_DIM_MS + 1, &s).1, Brightness::Bright);

    s.brightness = BrightnessView::Off;
    let t = 2 * IDLE_DIM_MS;
    assert_eq!(frame(&mut ui, t, &s).1, Brightness::Off);
    assert!(ui.asleep(t, &s));
    ui.input(t);
    assert_eq!(frame(&mut ui, t, &s).1, Brightness::Dim, "woken from off");
    assert_eq!(
        frame(&mut ui, t + WAKE_MS, &s).1,
        Brightness::Off,
        "back off after 10 s"
    );

    s.brightness = BrightnessView::Bright;
    s.powered = false;
    assert_eq!(
        frame(&mut ui, t + WAKE_MS, &s).1,
        Brightness::Off,
        "off when powered off"
    );
    ui.input(t + WAKE_MS);
    assert_eq!(
        frame(&mut ui, t + WAKE_MS, &s).1,
        Brightness::Off,
        "a touch does not light the main screen when powered off"
    );
    assert!(ui.asleep(t + WAKE_MS, &s));
    s.powered = true;
    s.mode = ModeView::Sleep;
    let t = t + 2 * WAKE_MS;
    assert_eq!(frame(&mut ui, t, &s).1, Brightness::Off, "off in Sleep");
    ui.input(t);
    assert_eq!(
        frame(&mut ui, t, &s).1,
        Brightness::Bright,
        "a touch shows Sleep"
    );
}

#[test]
fn fault_door_and_qr_light_the_panel_by_themselves() {
    let mut ui = Ui::new();
    let mut s = st();
    s.brightness = BrightnessView::Off;
    s.fault = Some(1);
    assert_eq!(frame(&mut ui, 1_000_000, &s).1, Brightness::Bright);
    s.fault = None;
    s.door_open = true;
    assert_eq!(frame(&mut ui, 1_000_000, &s).1, Brightness::Bright);
    s.door_open = false;
    s.powered = false;
    ui.show_qr(PAYLOAD, MANUAL, 60, 1_000_000).unwrap();
    assert_eq!(
        frame(&mut ui, 1_000_001, &s).1,
        Brightness::Bright,
        "QR shows when off, at full brightness"
    );
}

#[test]
fn a_fault_or_the_door_removes_the_qr_for_good() {
    for door in [false, true] {
        let mut ui = Ui::new();
        let mut s = st();
        ui.show_qr(PAYLOAD, MANUAL, 300, 0).unwrap();
        assert!(ui.qr_shown(1));
        if door {
            s.door_open = true;
        } else {
            s.fault = Some(2);
        }
        frame(&mut ui, 2, &s);
        assert!(!ui.qr_shown(2));
        s.door_open = false;
        s.fault = None;
        let (fb, _) = frame(&mut ui, 3, &s);
        let mut main = Ui::new();
        assert!(
            same(&fb, &frame(&mut main, 3, &s).0),
            "main screen, not the QR"
        );
    }
}

#[test]
fn a_window_without_a_code_marks_the_main_screen_until_it_ends() {
    let mut ui = Ui::new();
    let mut s = st();
    ui.show_qr(PAYLOAD, MANUAL, 300, 0).unwrap();
    ui.show_window(10_000, 0);
    assert!(!ui.qr_shown(0), "the mark replaces the code");
    assert_eq!(ui.window_left(0), Some(QR_MAX_S));
    assert_eq!(ui.window_left(1_500), Some(QR_MAX_S - 1));
    let (fb, brightness) = frame(&mut ui, 1_000, &s);
    let mut plain = Ui::new();
    let (main, plain_brightness) = frame(&mut plain, 1_000, &s);
    assert!(!same(&fb, &main), "mark drawn");
    assert_eq!(brightness, plain_brightness, "no wake of its own");
    // The door hides it with the main screen only; it comes back while the window lasts.
    s.door_open = true;
    frame(&mut ui, 2_000, &s);
    s.door_open = false;
    let (back, _) = frame(&mut ui, 3_000, &s);
    assert!(!same(&back, &frame(&mut Ui::new(), 3_000, &s).0));
    let end = u64::from(QR_MAX_S) * 1000;
    assert_eq!(ui.window_left(end), None);
    assert!(same(
        &frame(&mut ui, end, &s).0,
        &frame(&mut Ui::new(), end, &s).0
    ));
    ui.show_window(60, 0);
    ui.hide_qr();
    assert_eq!(ui.window_left(0), None);
    ui.show_window(60, 0);
    ui.show_qr(PAYLOAD, MANUAL, 60, 0).unwrap();
    assert_eq!(ui.window_left(0), None, "a code replaces the mark");
}

#[test]
fn identify_blinks_the_panel_until_it_ends_or_stops() {
    let mut ui = Ui::new();
    let mut s = st();
    // Dark by setting: identify lights it anyway.
    s.brightness = BrightnessView::Off;
    let start = 5_000;
    assert_eq!(frame(&mut ui, start, &s).1, Brightness::Off);
    ui.identify(3, start);
    assert!(ui.identifying(start));
    assert_eq!(frame(&mut ui, start, &s).1, Brightness::Bright);
    assert_eq!(
        frame(&mut ui, start + IDENTIFY_BLINK_MS, &s).1,
        Brightness::Off
    );
    assert_eq!(
        frame(&mut ui, start + 2 * IDENTIFY_BLINK_MS, &s).1,
        Brightness::Bright
    );
    assert_eq!(
        frame(&mut ui, start + 3_000, &s).1,
        Brightness::Off,
        "ended"
    );
    assert!(!ui.identifying(start + 3_000));
    // Powered off too; 0 stops at once.
    s.powered = false;
    ui.identify(60, 10_000);
    assert_eq!(frame(&mut ui, 10_000, &s).1, Brightness::Bright);
    ui.identify(0, 10_100);
    assert_eq!(frame(&mut ui, 10_100, &s).1, Brightness::Off);
    // Capped.
    ui.identify(u32::MAX, 0);
    assert!(ui.identifying(u64::from(IDENTIFY_MAX_S) * 1000 - 1));
    assert!(!ui.identifying(u64::from(IDENTIFY_MAX_S) * 1000));
    // An open door keeps its own screen, lit, without blinking.
    s.powered = true;
    s.door_open = true;
    ui.identify(60, 0);
    assert_eq!(frame(&mut ui, IDENTIFY_BLINK_MS, &s).1, Brightness::Bright);
}

#[test]
fn qr_expires_is_capped_and_refuses_bad_input() {
    let mut ui = Ui::new();
    let s = st();
    ui.show_qr(PAYLOAD, MANUAL, 10_000, 0).unwrap();
    assert!(ui.qr_shown(u64::from(QR_MAX_S) * 1000 - 1));
    frame(&mut ui, u64::from(QR_MAX_S) * 1000, &s);
    assert!(!ui.qr_shown(u64::from(QR_MAX_S) * 1000));
    assert_eq!(ui.show_qr(PAYLOAD, "1234", 60, 0), Err(QrRefused::BadCode));
    assert_eq!(
        ui.show_qr(PAYLOAD, "3497011233x", 60, 0),
        Err(QrRefused::BadCode)
    );
    let long = "MT:".to_string() + &"A".repeat(60);
    assert_eq!(ui.show_qr(&long, MANUAL, 60, 0), Err(QrRefused::TooLarge));
    assert!(!ui.qr_shown(0));
    ui.show_qr(PAYLOAD, MANUAL, 60, 0).unwrap();
    ui.hide_qr();
    assert!(!ui.qr_shown(0));
}

#[test]
fn qr_versions_and_scale() {
    let q = Qr::encode(PAYLOAD).unwrap();
    assert_eq!((q.side(), q.scale()), (21, 3));
    let q = Qr::encode("MT:Y.K9042C00KA0648G00ABCDEFGHIJ").unwrap();
    assert_eq!((q.side(), q.scale()), (25, 2));
    // Finder pattern corners are dark.
    assert!(q.dark(0, 0) && q.dark(24, 0) && q.dark(0, 24));
    assert!(!q.dark(25, 0));
}

#[test]
fn feedback_times_out_and_fault_clears_the_wrong_kind() {
    let mut ui = Ui::new();
    let mut s = st();
    ui.show(Overlay::ModeList(ModeView::Sleep), 0);
    assert!(ui.overlay(1_999).is_some());
    assert!(ui.overlay(2_000).is_none());
    ui.show(Overlay::Note(Note::Cancelled), 0);
    assert!(ui.overlay(999).is_some() && ui.overlay(1_000).is_none());

    ui.show(Overlay::ModeList(ModeView::Sleep), 10);
    s.fault = Some(1);
    frame(&mut ui, 11, &s);
    assert!(
        ui.overlay(11).is_none(),
        "mode list does not belong on the fault screen"
    );

    s.fault = None;
    frame(&mut ui, 12, &s);
    let hold = Overlay::Hold {
        action: HoldAction::RestartFan,
        steps: 3,
        countdown: None,
    };
    ui.show(hold, 12);
    s.fault = Some(1);
    frame(&mut ui, 13, &s);
    assert_eq!(
        ui.overlay(13),
        Some(hold),
        "restart feedback stays over the fault"
    );
}

#[test]
fn update_screen_beats_feedback() {
    let mut ui = Ui::new();
    let mut s = st();
    ui.show(Overlay::Note(Note::ChildLock), 0);
    s.update = Some(Some(10));
    let (fb, _) = frame(&mut ui, 1, &s);
    let mut plain = Ui::new();
    assert!(same(&fb, &frame(&mut plain, 1, &s).0));
}

#[test]
fn network_changes_do_not_wake_the_panel() {
    let mut ui = Ui::new();
    let mut s = st();
    s.brightness = BrightnessView::Off;
    s.mode = ModeView::Sleep;
    assert_eq!(frame(&mut ui, 100_000, &s).1, Brightness::Off);
    s.mode = ModeView::Auto;
    s.net = NetUi::Local;
    assert_eq!(frame(&mut ui, 100_001, &s).1, Brightness::Off);
}

#[test]
fn wifi_icon_blinks() {
    assert_eq!(net_icon(NetUi::Online, 777), NetIcon::Shown(15));
    assert_eq!(net_icon(NetUi::Commissioning, 0), NetIcon::Shown(15));
    assert_eq!(net_icon(NetUi::Commissioning, 500), NetIcon::Hidden);
    assert_eq!(net_icon(NetUi::Commissioning, 1_000), NetIcon::Shown(15));
    assert!(matches!(
        net_icon(NetUi::Connecting, 1_999),
        NetIcon::Shown(_)
    ));
    assert_eq!(net_icon(NetUi::Connecting, 2_000), NetIcon::Hidden);
    assert_eq!(net_icon(NetUi::Unprovisioned, 0), NetIcon::Hidden);
    assert_eq!(net_icon(NetUi::Unknown, 0), NetIcon::Hidden);
}

#[test]
fn burn_in_shift_moves_everything_but_the_qr() {
    let mut s = st();
    s.net = NetUi::Unprovisioned;
    let render = |now: u64, qr: bool| {
        let mut ui = Ui::new();
        if qr {
            ui.show_qr(PAYLOAD, MANUAL, 900, now).unwrap();
        }
        ui.input(now);
        frame(&mut ui, now, &s).0
    };
    let a = render(0, false);
    let b = render(SHIFT_MS, false);
    assert!(!same(&a, &b));
    // Step 1 is (1, -1): every pixel moved right and up.
    for y in 1..96u16 {
        for x in 0..127u16 {
            assert_eq!(b.get(x + 1, y - 1), a.get(x, y), "({x}, {y})");
        }
    }
    assert!(same(&render(0, true), &render(SHIFT_MS, true)));
}

#[test]
fn boot_logo_then_main() {
    let mut ui = Ui::new();
    let s = st();
    ui.boot(0);
    let (boot, b) = frame(&mut ui, 0, &s);
    assert_eq!(b, Brightness::Bright);
    let (main, _) = frame(&mut ui, 2_000, &s);
    assert!(!same(&boot, &main));
}

#[test]
fn ring_fill_steps() {
    assert_eq!(steps_for(0, 3_000), 0);
    assert_eq!(steps_for(1_500, 3_000), RING_STEPS / 2);
    assert_eq!(steps_for(9_000, 3_000), RING_STEPS);
    assert_eq!(steps_for(1, 0), RING_STEPS);
}

#[test]
fn short_strings() {
    assert_eq!(mm_ss(300).as_str(), "5:00");
    assert_eq!(mm_ss(59).as_str(), "0:59");
    let b = Buf::<4>::format(format_args!("abcdef"));
    assert_eq!(b.as_str(), "abcd");
    let b = Buf::<3>::format(format_args!("a\u{b5}\u{b5}"));
    assert_eq!(b.as_str(), "a\u{b5}", "cut on a character boundary");
}

proptest! {
    #[test]
    fn ring_fill_grows_and_stays_behind_the_end(steps in 0u16..RING_STEPS) {
        let draw = |s| {
            let mut fb = Framebuffer::new();
            ui_3h::ring::draw(&mut fb, s);
            fb
        };
        let (a, b) = (draw(steps), draw(steps + 1));
        let sum = |fb: &Framebuffer| fb.bytes().iter().map(|&v| u32::from(v >> 4) + u32::from(v & 15)).sum::<u32>();
        // The lit area never shrinks; the round end may shimmer by a level as it moves, which
        // the total absorbs.
        prop_assert!(sum(&b) + 2 >= sum(&a), "{} -> {}", sum(&a), sum(&b));
        // Left half (second half of the turn) stays dark until the fill gets there.
        if steps < RING_STEPS / 2 - 8 {
            for y in 9..64u16 {
                for x in 36..62u16 {
                    prop_assert!(a.get(x, y).unwrap() <= 3, "({}, {}) lit at {}", x, y, steps);
                }
            }
        }
    }

    #[test]
    fn any_main_status_renders(pm in proptest::option::of(0u16..=u16::MAX), t in proptest::option::of(-100i16..200),
                               rh in proptest::option::of(0u8..=255), fav in 0u8..=255, now in 0u64..10_000_000) {
        let mut ui = Ui::new();
        let mut s = st();
        s.pm25 = pm;
        s.temp = t;
        s.rh = rh;
        s.mode = ModeView::Favorite(fav);
        let _ = frame(&mut ui, now, &s);
    }
}

#[test]
fn temperature_follows_the_unit() {
    use ui_3h::screens::TempUnit;
    for (tenths, c, f) in [
        (220, 22, 72),
        (215, 22, 71),
        (0, 0, 32),
        (-50, -5, 23),
        (-178, -18, 0),
        (-400, -40, -40),
        (1000, 100, 212),
    ] {
        assert_eq!(TempUnit::Celsius.from_tenths_c(tenths), c, "{tenths}");
        assert_eq!(TempUnit::Fahrenheit.from_tenths_c(tenths), f, "{tenths}");
    }
    let mut ui = Ui::new();
    let mut s = st();
    s.temp = Some(22);
    let celsius = frame(&mut ui, 20_000, &s);
    let mut ui = Ui::new();
    s.temp = Some(72);
    s.temp_unit = TempUnit::Fahrenheit;
    let fahrenheit = frame(&mut ui, 20_000, &s);
    assert_ne!(celsius.0.bytes(), fahrenheit.0.bytes());
}
