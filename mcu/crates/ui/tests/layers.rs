//! Which screen is on top, for how long, and how bright the panel is.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod scene;

use drv_ssd1327::{Brightness, Framebuffer};
use purifier_ui::screens::{BrightnessView, ModeView};
use purifier_ui::ui::{IDENTIFY_BLINK_MS, IDENTIFY_MAX_S, IDLE_DIM_MS, SHIFT_MS, WAKE_MS};
use purifier_ui::{HoldAction, NetUi, Note, Overlay, Ui};
use scene::{MANUAL, PAYLOAD, frame, same, st};

#[test]
fn the_brightness_follows_the_setting_a_key_and_idle_time() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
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
}

#[test]
fn a_fault_an_open_door_and_a_code_light_the_panel() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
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
}

#[test]
fn identify_blinks_the_panel_until_it_ends_or_stops() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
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
}

#[test]
fn feedback_ends_in_time_and_a_fault_keeps_only_its_own() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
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
}

#[test]
fn an_update_is_shown_over_feedback() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
        let mut s = st();
        ui.show(Overlay::Note(Note::ChildLock), 0);
        s.update = Some(Some(10));
        let (fb, _) = frame(&mut ui, 1, &s);
        let mut plain = Ui::with_profile(profile);
        assert!(same(&fb, &frame(&mut plain, 1, &s).0));
    }
}

#[test]
fn network_changes_do_not_wake_the_panel() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
        let mut s = st();
        s.brightness = BrightnessView::Off;
        s.mode = ModeView::Sleep;
        assert_eq!(frame(&mut ui, 100_000, &s).1, Brightness::Off);
        s.mode = ModeView::Auto;
        s.net = NetUi::Local;
        assert_eq!(frame(&mut ui, 100_001, &s).1, Brightness::Off);
    }
}

#[test]
fn burn_in_shift_moves_everything_but_the_qr() {
    for profile in scene::profiles() {
        let mut s = st();
        s.net = NetUi::Unprovisioned;
        let render = |now: u64, qr: bool| {
            let mut ui = Ui::with_profile(profile);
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
}
