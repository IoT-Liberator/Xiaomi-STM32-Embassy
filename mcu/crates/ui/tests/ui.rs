//! Layer stack, brightness, timers and text coverage.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

use drv_ssd1327::{Brightness, Framebuffer};
use proptest::prelude::*;
use purifier_ui::assets as a;
use purifier_ui::fmt::{Buf, mm_ss};
use purifier_ui::qr::Qr;
use purifier_ui::ring::{Ring, STEPS, steps_for};
use purifier_ui::screens::{BarKind, BrightnessView, Functions, ModeView, NetIcon};
use purifier_ui::ui::{
    BOOT_MS, IDENTIFY_BLINK_MS, IDENTIFY_MAX_S, IDLE_DIM_MS, QR_MAX_S, SHIFT_MS, WAKE_MS, net_icon,
};
use purifier_ui::{HoldAction, NetUi, Note, Overlay, Profile, QrRefused, Status, Ui, art};

const PAYLOAD: &str = "MT:Y.K9042C00KA0648G00";
const MANUAL: &str = "34970112332";

fn st() -> Status {
    Status {
        powered: true,
        mode: ModeView::Auto,
        pm25: Some(12),
        temp: Some(22),
        temp_unit: purifier_ui::screens::TempUnit::Celsius,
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

fn frame(ui: &mut Ui, now: u64, s: &Status) -> (Framebuffer, Brightness) {
    let mut fb = Framebuffer::new();
    let f = ui.render(now, s, &mut fb);
    (fb, f.brightness)
}

fn same(a: &Framebuffer, b: &Framebuffer) -> bool {
    a.bytes() == b.bytes()
}

const HOLDS: [HoldAction; 14] = [
    HoldAction::PowerOn,
    HoldAction::PowerOff,
    HoldAction::Sound(true),
    HoldAction::Sound(false),
    HoldAction::MatterCode,
    HoldAction::Pairing { unlock: false },
    HoldAction::Pairing { unlock: true },
    HoldAction::NetworkReset { unlock: false },
    HoldAction::NetworkReset { unlock: true },
    HoldAction::FactoryReset,
    HoldAction::Lock(true),
    HoldAction::Lock(false),
    HoldAction::ResetFilter,
    HoldAction::RestartFan,
];

#[test]
fn every_string_drawn_has_its_glyphs() {
    for h in HOLDS {
        assert!(a::TITLE.covers(h.title()), "{}", h.title());
        assert!(a::TITLE.measure(h.title(), 0) <= 128, "{}", h.title());
    }
    assert!(a::TITLE.covers("Resetting"));
    for m in ModeView::CYCLE {
        assert!(a::NAME.covers(m.name()), "{}", m.name());
    }
    assert!(a::NAME.covers("Child lock") && a::NAME.covers("Unlocked"));
    assert!(a::LABEL.covers("PM2.5") && a::LABEL.covers("Do not unplug"));
    assert!(a::SECOND.covers("PM10") && a::SECOND.covers("TVOC"));
    assert!(a::CLIMATE.covers("\u{2212}0123456789"));
    assert!(a::UNIT.covers("\u{b0}C\u{b0}F%"));
    assert!(a::UPDATE.covers("0123456789%") && a::PERCENT_SIGN.covers("%"));
    for font in [
        &a::PM,
        &a::PM_SMALL,
        &a::PERCENT,
        &a::PERCENT_100,
        &a::CODE,
        &a::CODE_BIG,
        &a::CODE_21,
    ] {
        assert!(font.covers("0123456789"));
    }
    for font in [&a::TIMER, &a::CODE_TIME, &a::LABEL, &a::UNIT] {
        assert!(font.covers("0123456789:"));
    }
}

/// Lit segments of the bar on the right.
fn lit(fb: &Framebuffer) -> usize {
    (0..4)
        .filter(|i| fb.get(116, 60 - 11 * i) == Some(15))
        .count()
}

#[test]
fn pm25_bar_has_hysteresis_of_three() {
    let mut ui = Ui::new();
    let mut s = st();
    for (pm, segments) in [
        (Some(35), 1),
        (Some(36), 2),
        (Some(33), 2),
        (Some(32), 1),
        (Some(151), 4),
        (Some(148), 4),
        (Some(147), 3),
        (None, 0),
        (Some(147), 3),
    ] {
        s.pm25 = pm;
        assert_eq!(lit(&frame(&mut ui, 1_000, &s).0), segments, "{pm:?}");
    }
}

#[test]
fn bar_of_a_second_reading_ignores_pm25() {
    for bar in [BarKind::Pm10, BarKind::Tvoc] {
        let mut ui = Ui::with_profile(Profile::new(true, bar, &art::FOUR_PRO));
        let mut s = st();
        s.pm25 = Some(300);
        assert_eq!(lit(&frame(&mut ui, 1_000, &s).0), 0, "no second reading");
        for (level, segments) in [(0, 1), (1, 2), (3, 4), (9, 4)] {
            s.second = Some(level);
            assert_eq!(lit(&frame(&mut ui, 1_000, &s).0), segments);
        }
    }
}

#[test]
fn every_hold_has_a_picture_of_its_own() {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for action in HOLDS {
        let mut ui = Ui::new();
        ui.show(
            Overlay::Hold {
                action,
                steps: 100,
                countdown: Some(7),
            },
            0,
        );
        // The icon alone, without ring and name.
        let fb = frame(&mut ui, 0, &st()).0;
        let icon: Vec<u8> = (14..58)
            .flat_map(|y| (38..128).map(move |x| (x, y)))
            .map(|(x, y)| fb.get(x, y).unwrap())
            .collect();
        let power = matches!(action, HoldAction::PowerOff);
        assert_eq!(seen.contains(&icon), power, "{action:?}");
        seen.push(icon);
    }
}

#[test]
fn an_open_cover_and_an_open_door_have_their_own_pictures() {
    let shot = |art, door, cover| {
        let mut ui = Ui::with_profile(Profile::new(true, BarKind::Pm10, art));
        let mut s = st();
        (s.door_open, s.cover_open) = (door, cover);
        frame(&mut ui, 0, &s)
    };
    let door = shot(&art::FOUR_PRO, true, false);
    let cover = shot(&art::FOUR_PRO, false, true);
    assert_eq!((door.1, cover.1), (Brightness::Bright, Brightness::Bright));
    assert!(!same(&door.0, &cover.0));
    assert!(same(&door.0, &shot(&art::FOUR_PRO, true, true).0));
    // The Elite has a cover only, and one contact.
    assert!(same(
        &shot(&art::ELITE, true, false).0,
        &shot(&art::ELITE, false, true).0
    ));
}

#[test]
fn the_warning_triangle_never_moves() {
    let mut s = st();
    let mut alerts = Vec::new();
    for model in [
        &art::THREE_H,
        &art::FOUR,
        &art::FOUR_PRO,
        &art::ELITE,
        &art::SMARTMI,
    ] {
        let mut ui = Ui::with_profile(Profile::new(true, BarKind::Pm25, model));
        s.fault = Some(1);
        alerts.push(frame(&mut ui, 0, &s).0);
        s.fault = None;
        s.door_open = true;
        alerts.push(frame(&mut ui, 0, &s).0);
        s.door_open = false;
        for note in [
            Note::FilterUnknown,
            Note::FilterLife(0),
            Note::NoControllerSlot,
        ] {
            ui.show(Overlay::Note(note), 0);
            alerts.push(frame(&mut ui, 0, &s).0);
        }
    }
    // Both edges, row by row: two pixels down for each pixel across.
    let row = |fb: &Framebuffer, y: u16| -> Vec<u8> {
        (93..124).map(|x| fb.get(x, y).unwrap()).collect()
    };
    let first = &alerts[0];
    for y in 60..69 {
        let r = row(first, y);
        let half = usize::from(y - 59) / 2;
        assert!(half == 0 || r[16 - half..=14 + half].iter().all(|&v| v == 15));
        let side = &r[14 - half..=16 + half];
        assert!(side.iter().eq(side.iter().rev()), "row {y}");
        for fb in &alerts {
            assert_eq!(&row(fb, y)[14 - half..=16 + half], side);
        }
    }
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
    ui.show(Overlay::Mode(ModeView::Sleep), 0);
    assert!(ui.overlay(1_999).is_some());
    assert!(ui.overlay(2_000).is_none());
    ui.show(Overlay::Note(Note::Cancelled), 0);
    assert!(ui.overlay(999).is_some() && ui.overlay(1_000).is_none());

    ui.show(Overlay::Mode(ModeView::Sleep), 10);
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
fn wifi_icon_moves_with_the_state() {
    assert_eq!(net_icon(NetUi::Online, 777), NetIcon::Online);
    assert_eq!(net_icon(NetUi::Local, 777), NetIcon::Local);
    for (now, icon) in [
        (0, NetIcon::Online),
        (399, NetIcon::Online),
        (400, NetIcon::Hidden),
        (1_599, NetIcon::Hidden),
        (1_600, NetIcon::Online),
    ] {
        assert_eq!(net_icon(NetUi::Commissioning, now), icon, "{now}");
    }
    for (now, arcs) in [(0, 0), (400, 1), (800, 2), (1_200, 3), (1_600, 0)] {
        assert_eq!(net_icon(NetUi::Connecting, now), NetIcon::Joining(arcs));
    }
    assert_eq!(net_icon(NetUi::Unprovisioned, 0), NetIcon::Unprovisioned);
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
    // No step pushes anything but the ends of the dividing line off the panel.
    let sum = |fb: &Framebuffer| {
        fb.bytes()
            .iter()
            .map(|&v| u32::from(v >> 4) + u32::from(v & 15))
            .sum::<u32>()
    };
    for step in 0..8 {
        assert!(
            sum(&render(step * SHIFT_MS, false)) + 16 >= sum(&a),
            "{step}"
        );
    }
}

#[test]
fn boot_logo_brightens_turns_and_makes_way() {
    let mut ui = Ui::new();
    let s = st();
    ui.boot(0);
    // The filter waits for the logo.
    ui.show(Overlay::Note(Note::FilterLife(79)), 500);
    let (dark, b) = frame(&mut ui, 0, &s);
    assert_eq!(b, Brightness::Bright);
    assert!(dark.bytes().iter().all(|&v| v == 0));
    let (rest, _) = frame(&mut ui, 1_000, &s);
    let (half, _) = frame(&mut ui, 1_600, &s);
    let (full, _) = frame(&mut ui, 2_200, &s);
    assert!(same(&rest, &full), "one turn takes 1.2 s");
    assert!(!same(&rest, &half));
    for y in 0..96 {
        for x in (0..27).chain(75..128) {
            assert_eq!(rest.get(x, y), half.get(x, y), "only the ring moves");
        }
    }
    let mut plain = Ui::new();
    plain.show(Overlay::Note(Note::FilterLife(79)), BOOT_MS);
    assert!(same(
        &frame(&mut ui, BOOT_MS, &s).0,
        &frame(&mut plain, BOOT_MS, &s).0
    ));
    let main = frame(&mut Ui::new(), BOOT_MS + 3_000, &s).0;
    assert!(same(&frame(&mut ui, BOOT_MS + 3_000, &s).0, &main));
}

#[test]
fn ring_fill_steps() {
    assert_eq!(steps_for(0, 3_000), 0);
    assert_eq!(steps_for(1_500, 3_000), STEPS / 2);
    assert_eq!(steps_for(9_000, 3_000), STEPS);
    assert_eq!(steps_for(1, 0), STEPS);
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
    fn ring_fill_grows_and_stays_behind_the_end(steps in 0u16..STEPS) {
        const RING: Ring = Ring { x: 64, y: 36, radius: 32, width: 4 };
        let draw = |s| {
            let mut fb = Framebuffer::new();
            RING.draw(&mut fb, s);
            fb
        };
        let (a, b) = (draw(steps), draw(steps + 1));
        let sum = |fb: &Framebuffer| fb.bytes().iter().map(|&v| u32::from(v >> 4) + u32::from(v & 15)).sum::<u32>();
        // The lit area never shrinks; the round end may shimmer by a few levels as it moves.
        prop_assert!(sum(&b) + 8 >= sum(&a), "{} -> {}", sum(&a), sum(&b));
        // The second half of the turn stays dark until the fill gets there.
        if (8..STEPS / 2 - 12).contains(&steps) {
            for y in 9..64u16 {
                for x in 30..60u16 {
                    prop_assert!(a.get(x, y).unwrap() <= 4, "({}, {}) lit at {}", x, y, steps);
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
    use purifier_ui::screens::TempUnit;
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
