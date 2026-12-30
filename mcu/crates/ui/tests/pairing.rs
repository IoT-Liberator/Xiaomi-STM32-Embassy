//! The pairing code and the mark of a window without one: when they come and go.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod scene;

use purifier_ui::qr::Qr;
use purifier_ui::ui::QR_MAX_S;
use purifier_ui::{QrRefused, Ui};
use scene::{MANUAL, PAYLOAD, frame, same, st};

#[test]
fn a_fault_or_the_door_removes_the_qr_for_good() {
    for profile in scene::profiles() {
        for door in [false, true] {
            let mut ui = Ui::with_profile(profile);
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
            let mut main = Ui::with_profile(profile);
            assert!(
                same(&fb, &frame(&mut main, 3, &s).0),
                "main screen, not the QR"
            );
        }
    }
}

#[test]
fn a_window_without_a_code_marks_the_main_screen_until_it_ends() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
        let mut s = st();
        ui.show_qr(PAYLOAD, MANUAL, 300, 0).unwrap();
        ui.show_window(10_000, 0);
        assert!(!ui.qr_shown(0), "the mark replaces the code");
        assert_eq!(ui.window_left(0), Some(QR_MAX_S));
        assert_eq!(ui.window_left(1_500), Some(QR_MAX_S - 1));
        let (fb, brightness) = frame(&mut ui, 1_000, &s);
        let mut plain = Ui::with_profile(profile);
        let (main, plain_brightness) = frame(&mut plain, 1_000, &s);
        assert!(!same(&fb, &main), "mark drawn");
        assert_eq!(brightness, plain_brightness, "no wake of its own");
        // The door hides it with the main screen only; it comes back while the window lasts.
        s.door_open = true;
        frame(&mut ui, 2_000, &s);
        s.door_open = false;
        let (back, _) = frame(&mut ui, 3_000, &s);
        assert!(!same(
            &back,
            &frame(&mut Ui::with_profile(profile), 3_000, &s).0
        ));
        let end = u64::from(QR_MAX_S) * 1000;
        assert_eq!(ui.window_left(end), None);
        assert!(same(
            &frame(&mut ui, end, &s).0,
            &frame(&mut Ui::with_profile(profile), end, &s).0
        ));
        ui.show_window(60, 0);
        ui.hide_qr();
        assert_eq!(ui.window_left(0), None);
        ui.show_window(60, 0);
        ui.show_qr(PAYLOAD, MANUAL, 60, 0).unwrap();
        assert_eq!(ui.window_left(0), None, "a code replaces the mark");
    }
}

#[test]
fn a_code_ends_in_time_and_bad_input_is_refused() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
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
}

#[test]
fn a_longer_payload_gets_a_larger_code_of_smaller_modules() {
    let q = Qr::encode(PAYLOAD).unwrap();
    assert_eq!((q.side(), q.scale()), (21, 3));
    let q = Qr::encode("MT:Y.K9042C00KA0648G00ABCDEFGHIJ").unwrap();
    assert_eq!((q.side(), q.scale()), (25, 2));
    // Finder pattern corners are dark.
    assert!(q.dark(0, 0) && q.dark(24, 0) && q.dark(0, 24));
    assert!(!q.dark(25, 0));
}
