//! What is drawn: the bar, icons, alerts, rings and the boot logo.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod scene;

use drv_ssd1327::{Brightness, Framebuffer};
use proptest::prelude::*;
use purifier_profiles::Model;
const MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
const MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
const VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
use purifier_ui::ring::{Ring, STEPS, steps_for};
use purifier_ui::screens::{ModeView, NetIcon};
use purifier_ui::ui::{BOOT_MS, net_icon};
use purifier_ui::{HoldAction, NetUi, Note, Overlay, Profile, SecondaryReading, Ui};
use scene::{HOLDS, frame, same, st};

/// Lit segments of the bar on the right.
fn lit(fb: &Framebuffer) -> usize {
    (0..4)
        .filter(|i| fb.get(116, 60 - 11 * i) == Some(15))
        .count()
}

#[test]
fn pm25_bar_has_hysteresis_of_three() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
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
}

#[test]
fn the_right_bar_follows_live_measurements_and_clears_its_label() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
        let mut s = st();
        let mut labels = Vec::new();
        for (pm25, second, segments) in [
            (Some(300), Some(SecondaryReading::Coarse(8)), 1),
            (Some(300), Some(SecondaryReading::Pm10(39)), 2),
            (None, Some(SecondaryReading::Pm10(80)), 3),
            (Some(300), Some(SecondaryReading::Tvoc(0)), 1),
            (Some(300), None, 4),
            (None, None, 0),
        ] {
            (s.pm25, s.secondary) = (pm25, second);
            let (fb, _) = frame(&mut ui, 1_000, &s);
            let label: Vec<_> = (7..14)
                .flat_map(|y| (96..127).map(move |x| (x, y)))
                .map(|(x, y)| fb.get(x, y).unwrap())
                .collect();
            assert_eq!(lit(&fb), segments);
            assert_eq!(label.iter().any(|&pixel| pixel != 0), second.is_some());
            assert_eq!(fb.get(116, 60), Some(if segments == 0 { 0 } else { 15 }));
            labels.push(label);
        }
        assert_ne!(
            labels[0], labels[1],
            "coarse index and PM10 have different labels"
        );
        assert_eq!(
            labels[1], labels[2],
            "PM10 label stays when PM2.5 is missing"
        );
        assert_ne!(labels[1], labels[3], "TVOC keeps its separate label");
    }
}

#[test]
fn every_hold_has_a_picture_of_its_own() {
    for profile in scene::profiles() {
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for action in HOLDS {
            let mut ui = Ui::with_profile(profile);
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
}

#[test]
fn an_open_cover_and_an_open_door_have_their_own_pictures() {
    let shot = |product, door, cover| {
        let mut ui = Ui::with_profile(Profile::for_product(product));
        let mut s = st();
        (s.door_open, s.cover_open) = (door, cover);
        frame(&mut ui, 0, &s)
    };
    for product in [&MB5, &VB4] {
        let door = shot(product, true, false);
        let cover = shot(product, false, true);
        assert_eq!((door.1, cover.1), (Brightness::Bright, Brightness::Bright));
        assert!(!same(&door.0, &cover.0));
        assert!(same(&door.0, &shot(product, true, true).0));
    }
    // The Elite has a cover only, and one contact.
    assert!(same(
        &shot(&MEB1, true, false).0,
        &shot(&MEB1, false, true).0
    ));
}

#[test]
fn the_warning_triangle_never_moves() {
    let mut s = st();
    let mut alerts = Vec::new();
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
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
fn boot_logo_brightens_turns_and_makes_way() {
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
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
        let mut plain = Ui::with_profile(profile);
        plain.show(Overlay::Note(Note::FilterLife(79)), BOOT_MS);
        assert!(same(
            &frame(&mut ui, BOOT_MS, &s).0,
            &frame(&mut plain, BOOT_MS, &s).0
        ));
        let main = frame(&mut Ui::with_profile(profile), BOOT_MS + 3_000, &s).0;
        assert!(same(&frame(&mut ui, BOOT_MS + 3_000, &s).0, &main));
    }
}

#[test]
fn the_ring_fills_in_proportion_to_the_time() {
    assert_eq!(steps_for(0, 3_000), 0);
    assert_eq!(steps_for(1_500, 3_000), STEPS / 2);
    assert_eq!(steps_for(9_000, 3_000), STEPS);
    assert_eq!(steps_for(1, 0), STEPS);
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
    fn any_status_can_be_drawn(pm in proptest::option::of(0u16..=u16::MAX), t in proptest::option::of(-100i16..200),
                               rh in proptest::option::of(0u8..=255), fav in 0u8..=255, now in 0u64..10_000_000) {
        let mut s = st();
        s.pm25 = pm;
        s.temp = t;
        s.rh = rh;
        s.mode = ModeView::Favorite(fav);
        for profile in scene::profiles() {
            let _ = frame(&mut Ui::with_profile(profile), now, &s);
        }
    }
}
