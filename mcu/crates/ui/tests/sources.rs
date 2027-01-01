//! Hardware-independent snapshots of all five OLED panels. All labels are synthetic.
mod binding;
mod product;
mod scene;

use binding::{IKEA, PURIFIER, T, demand, observation, snapshot, sources};
use display_core::{Brightness, Framebuffer};
use external_air::{Channel, Show, Value};
use purifier_profiles::Model;
use purifier_ui::{
    Effect, Note, Overlay, Profile, SecondaryReading, Status, Ui,
    keys::{Controls, Input, Key},
    panel::Presentation,
    screens::{BrightnessView, ModeView},
};
use scene::{frame, same, st};

fn region(fb: &Framebuffer, x: u16, y: u16, right: u16, bottom: u16) -> Vec<u8> {
    (y..=bottom)
        .flat_map(|j| (x..=right).map(move |i| fb.get(i, j).unwrap()))
        .collect()
}

fn footer(fb: &Framebuffer) -> Vec<u8> {
    region(fb, 0, 73, 81, 95)
}

fn main(ui: &mut Ui, status: &Status, now: u64) -> Framebuffer {
    let (fb, b) = frame(ui, now, status);
    assert_eq!(b, Brightness::Bright);
    fb
}

#[test]
fn the_demand_source_names_the_footer_for_exactly_three_seconds() {
    for board in scene::products() {
        let mut sources = sources();
        let mut deck = Presentation::default();
        let mut panel = product::panel(board);
        let ui = panel.ui();
        let local = main(ui, &st(), T);
        let status = snapshot(board, &mut sources, &mut deck, T, st());
        assert_eq!(status.pm25, Some(34));
        assert_eq!(
            sources.dominant().unwrap().id,
            PURIFIER,
            "{}",
            board.wire.model
        );
        assert_eq!(status.secondary, Some(SecondaryReading::Coarse(39)));
        let steady = main(ui, &status, T + 160);
        assert_ne!(footer(&steady), footer(&local));
        assert_ne!(
            region(&steady, 55, 0, 71, 16),
            region(&local, 55, 0, 71, 16)
        );
        assert_eq!(
            region(&steady, 82, 73, 127, 95),
            region(&local, 82, 73, 127, 95)
        );
        let fades =
            [0, 80, 159, 160, 2840, 2999, 3000].map(|elapsed| main(ui, &status, T + elapsed));
        for (frame, elapsed) in fades.iter().zip([0, 80, 159, 160, 2840, 2999, 3000]) {
            assert_eq!(region(frame, 0, 0, 127, 71), region(&steady, 0, 0, 127, 71));
            assert_eq!(
                region(frame, 82, 72, 127, 95),
                region(&steady, 82, 72, 127, 95)
            );
            assert_eq!(footer(frame) == footer(&local), elapsed == 3000);
        }
        let max = |fb: &Framebuffer| footer(fb).into_iter().max().unwrap();
        assert!(max(&fades[0]) < max(&fades[1]));
        assert!(max(&fades[1]) < max(&fades[3]));
        assert_eq!(max(&fades[3]), max(&fades[4]));
        assert!(max(&fades[5]) < max(&fades[4]));
        sources
            .observe(
                T + 3001,
                observation(PURIFIER, 2, [Some(21), None, Some(81), None, None, None]),
            )
            .unwrap();
        let status = snapshot(board, &mut sources, &mut deck, T + 3001, st());
        assert_eq!(footer(&main(ui, &status, T + 3150)), footer(&local));
        sources.clear_external();
        let status = snapshot(board, &mut sources, &mut deck, T + 4000, st());
        let back = main(ui, &status, T + 4160);
        assert_ne!(footer(&back), footer(&local));
        assert_eq!(region(&back, 0, 0, 127, 71), region(&local, 0, 0, 127, 71));
        assert!(same(&main(ui, &status, T + 7000), &local));
    }
}

#[test]
fn names_have_fixed_bounds_and_do_not_define_identity() {
    assert!(purifier_ui::assets::TITLE.covers("Știință ÎÂĂ șțâî…?"));
    for board in scene::products() {
        let mut panel = product::panel(board);
        let ui = panel.ui();
        let mut sources = sources();
        let mut deck = Presentation::default();
        let base = main(ui, &st(), T);
        for (n, name) in [
            "",
            "Dormitor Ștefan",
            "șțî",
            "厅🪟",
            "WWWWWWWWWWWWWWWWWWWWWWWW",
            "4 Pro",
        ]
        .into_iter()
        .enumerate()
        {
            let at = T + n as u64 * 200;
            sources.register(PURIFIER, name, 7).unwrap();
            let status = snapshot(board, &mut sources, &mut deck, at, st());
            let picture = main(ui, &status, at + 160);
            assert_eq!(
                region(&picture, 82, 73, 127, 95),
                region(&base, 82, 73, 127, 95)
            );
            assert!(footer(&picture).iter().any(|&v| (1..15).contains(&v)));
        }
        // Equal labels on two distinct devices must not suppress a change.
        sources.register(IKEA, "4 Pro", 0x31).unwrap();
        let status = snapshot(board, &mut sources, &mut deck, T + 3100, st());
        assert_eq!(footer(&main(ui, &status, T + 3100)), footer(&base));
        assert!(sources.remove(PURIFIER));
        let status = snapshot(board, &mut sources, &mut deck, T + 3500, st());
        assert_ne!(footer(&main(ui, &status, T + 3700)), footer(&base));
    }
}

#[test]
fn stale_local_radio_hold_does_not_replace_missing_digits() {
    for board in scene::products() {
        let mut sources = sources();
        let mut deck = Presentation::default();
        let status = snapshot(board, &mut sources, &mut deck, T + 60_000, st());
        assert_eq!(status.pm25, None);
        let mut missing = st();
        missing.pm25 = None;
        assert!(same(
            &main(
                &mut Ui::with_profile(Profile::for_product(board)),
                &status,
                T + 60_000
            ),
            &main(
                &mut Ui::with_profile(Profile::for_product(board)),
                &missing,
                T + 60_000
            )
        ));
    }
}

#[test]
fn one_pass_uses_only_comparable_pollutants_and_expires_each_cell() {
    for board in scene::products() {
        let mut panel = product::panel(board);
        let ui = panel.ui();
        let mut deck = Presentation::default();
        let mut sources = sources();
        let mut at = |sources: &mut external_air::Sources, ms| {
            let status = snapshot(board, sources, &mut deck, T + ms, st());
            main(ui, &status, T + ms)
        };
        let _ = at(&mut sources, 0);
        let ordinary = at(&mut sources, 3000);
        sources.pending_show = Some(Show::All);
        let first = at(&mut sources, 4000);
        assert_eq!(first.get(2, 56), Some(15)); // ALPSTUGA, the PM2.5 maximum
        assert!(same(&first, &at(&mut sources, 6999)));
        let second = at(&mut sources, 7000);
        assert_eq!(second.get(2, 80), Some(15)); // Only 4 Pro has PM10.
        assert_ne!(
            region(&first, 0, 0, 127, 18),
            region(&second, 0, 0, 127, 18)
        );
        assert!(same(&second, &at(&mut sources, 9999)));
        let third = at(&mut sources, 10_000);
        assert_ne!(
            region(&second, 0, 0, 127, 18),
            region(&third, 0, 0, 127, 18)
        );
        assert_eq!(third.get(2, 80), Some(15));
        assert!(same(&at(&mut sources, 13_000), &ordinary));
        sources.pending_show = Some(Show::One(IKEA));
        let detail = at(&mut sources, 14_000);
        let mut update = observation(IKEA, 2, [Some(34), None, None, None, None, None]);
        update.remaining_ms = 50;
        sources.observe(T + 14_000, update).unwrap();
        let missing = at(&mut sources, 14_050);
        assert_ne!(
            region(&detail, 44, 21, 86, 43),
            region(&missing, 44, 21, 86, 43)
        );
        assert_eq!(
            region(&detail, 4, 50, 126, 94),
            region(&missing, 4, 50, 126, 94)
        );
        assert_eq!(
            region(&detail, 0, 0, 90, 18),
            region(&at(&mut sources, 18_999), 0, 0, 90, 18)
        );
        assert_ne!(
            region(&detail, 0, 0, 90, 18),
            region(&at(&mut sources, 19_000), 0, 0, 90, 18)
        );
    }
}

#[test]
fn eight_sources_fill_three_pages_per_pollutant_and_return_once() {
    for board in scene::products() {
        let mut sources = sources();
        for n in 3..=8 {
            sources.register(n, &format!("Room {n}"), 0x09).unwrap();
            sources
                .observe(
                    T,
                    observation(n, 1, [Some(11), None, None, Some(n.into()), None, None]),
                )
                .unwrap();
        }
        let mut deck = Presentation::default();
        let mut panel = product::panel(board);
        let ui = panel.ui();
        sources.pending_show = Some(Show::All);
        let mut pages = Vec::new();
        for i in 0..12 {
            let time = T + 3000 * i;
            let status = snapshot(board, &mut sources, &mut deck, time, st());
            let picture = main(ui, &status, time);
            let header = region(&picture, 0, 0, 127, 18);
            assert!(!pages.contains(&header));
            pages.push(header);
            if i == 5 {
                // A TVOC maximum of eight ppb on the last row of page three.
                assert_eq!(picture.get(2, 80), Some(15));
            }
        }
        let status = snapshot(board, &mut sources, &mut deck, T + 36_000, st());
        assert!(!pages.contains(&region(&main(ui, &status, T + 36_000), 0, 0, 127, 18)));
    }
}

#[test]
fn no_request_wakes_the_panel_or_competes_with_another_layer() {
    for board in scene::products() {
        for case in 0..14 {
            let mut plain = product::panel(board);
            let mut shown = product::panel(board);
            let mut status = st();
            match case {
                0 => status.powered = false,
                1 => status.brightness = BrightnessView::Off,
                2 => status.mode = ModeView::Sleep,
                3 => status.mode = ModeView::Favorite(5),
                4 => status.mode = ModeView::Level(2),
                5 => status.update = Some(Some(20)),
                6 => status.door_open = true,
                7 => status.cover_open = true,
                8 => status.fault = Some(1),
                9 => status.child_lock = true,
                _ => (),
            }
            for panel in [&mut plain, &mut shown] {
                match case {
                    10 => panel
                        .ui()
                        .show_qr(scene::PAYLOAD, scene::MANUAL, 60, T)
                        .unwrap(),
                    11 => panel.ui().show_window(60, T),
                    12 => panel.ui().show(Overlay::Note(Note::FilterLife(82)), T),
                    13 => panel.ui().identify(2, T),
                    _ => (),
                }
            }
            let mut sources = sources();
            let mut deck = Presentation::default();
            let mut baseline = status;
            if matches!(case, 9 | 11) {
                // A lock or commissioning countdown keeps the live Auto digits.
                baseline = snapshot(board, &mut sources, &mut deck, T, status);
            }
            sources.pending_show = Some(Show::All);
            let requested = snapshot(board, &mut sources, &mut deck, T, status);
            assert!(sources.pending_show.is_none());
            let (expected, level) = frame(plain.ui(), T + 300, &baseline);
            let (actual, actual_level) = frame(shown.ui(), T + 300, &requested);
            assert_eq!(level, actual_level);
            assert!(
                same(&expected, &actual),
                "case {case}, {}",
                board.wire.model
            );
            if case <= 2 {
                assert_eq!(level, Brightness::Off);
            }
        }
    }
}

#[test]
fn cancel_or_a_user_action_ends_the_pass_without_consuming_the_key() {
    for board in scene::products() {
        let mut sources = sources();
        let mut deck = Presentation::default();
        let mut panel = product::panel(board);
        let ui = panel.ui();
        let _ = snapshot(board, &mut sources, &mut deck, T, st());
        let ordinary = snapshot(board, &mut sources, &mut deck, T + 3100, st());
        let expected = main(ui, &ordinary, T + 3100);
        sources.pending_show = Some(Show::Details);
        let cards = snapshot(board, &mut sources, &mut deck, T + 3200, st());
        assert!(!same(&main(ui, &cards, T + 3200), &expected));
        ui.input(T + 3300);
        assert!(same(&main(ui, &cards, T + 3300), &expected));
        let next = snapshot(board, &mut sources, &mut deck, T + 6200, st());
        assert!(same(&main(ui, &next, T + 6200), &expected));
        sources.pending_show = Some(Show::One(PURIFIER));
        let single = snapshot(board, &mut sources, &mut deck, T + 6400, st());
        assert!(!same(&main(ui, &single, T + 6400), &expected));
        sources.pending_show = Some(Show::Cancel);
        let done = snapshot(board, &mut sources, &mut deck, T + 6450, st());
        assert!(same(&main(ui, &done, T + 6450), &expected));

        // Exercise the real mode key on each panel. The touch key acknowledges
        // on press, Smartmi on release, and the other panels on a settings change.
        let mut keys = Controls::new(board);
        sources.pending_show = Some(Show::All);
        let page = snapshot(board, &mut sources, &mut deck, T + 6800, st());
        let mode = |pressed| match board.model.model() {
            Model::Mb3 => Input::Edge(Key::Touch, pressed),
            Model::Za1 => Input::Mask(Some(u8::from(pressed))),
            Model::Meb1 | Model::Mb5 | Model::Vb4 => Input::Mask(Some(if pressed { 2 } else { 0 })),
            Model::Mb4 | Model::Mb4a | Model::Rmb1 => unreachable!(),
        };
        keys.sample(T + 6800, mode(false), &page, ui);
        let down = keys.sample(T + 6900, mode(true), &page, ui);
        if board.model == Model::Mb3.expect_buffered() {
            assert_eq!(down.iter().collect::<Vec<_>>(), [Effect::Chirp]);
            assert!(same(&main(ui, &page, T + 6900), &expected));
        } else {
            assert!(down.is_empty());
        }
        let up = keys.sample(T + 7000, mode(false), &page, ui);
        let expected_actions: &[Effect] = if board.model == Model::Za1.expect_buffered() {
            &[Effect::NextMode, Effect::Chirp]
        } else {
            &[Effect::NextMode]
        };
        assert_eq!(
            up.iter().collect::<Vec<_>>(),
            expected_actions,
            "{}",
            board.wire.model
        );
        // Once the mode preview ends the interrupted page must stay dismissed.
        assert!(same(&main(ui, &page, T + 9000), &expected));
    }
}

#[test]
fn source_details_refresh_invalid_and_null_values_without_resurrecting_them() {
    for board in scene::products() {
        let mut sources = sources();
        let mut deck = Presentation::default();
        let mut ui = Ui::with_profile(Profile::for_product(board));
        sources.pending_show = Some(Show::Details);
        let local = snapshot(board, &mut sources, &mut deck, T, st());
        let first = main(&mut ui, &local, T);
        let next = snapshot(board, &mut sources, &mut deck, T + 2999, st());
        assert_eq!(
            region(&first, 0, 20, 127, 95),
            region(&main(&mut ui, &next, T + 2999), 0, 20, 127, 95)
        );
        let second = snapshot(board, &mut sources, &mut deck, T + 3000, st());
        let ikea = main(&mut ui, &second, T + 3000);
        assert_ne!(region(&first, 0, 0, 90, 18), region(&ikea, 0, 0, 90, 18));
        let mut report = observation(IKEA, 2, [None; 6]);
        report.values[Channel::Temperature as usize] = Some(Value::Invalid);
        report.values[Channel::Humidity as usize] = Some(Value::Null);
        sources.observe(T + 3001, report).unwrap();
        let changed = snapshot(board, &mut sources, &mut deck, T + 3001, st());
        let blank = main(&mut ui, &changed, T + 3001);
        assert_ne!(
            region(&ikea, 40, 44, 86, 67),
            region(&blank, 40, 44, 86, 67)
        );
        assert_ne!(
            region(&ikea, 40, 68, 86, 95),
            region(&blank, 40, 68, 86, 95)
        );
        assert_eq!(
            region(&ikea, 40, 22, 86, 43),
            region(&blank, 40, 22, 86, 43)
        );
        let third = snapshot(board, &mut sources, &mut deck, T + 6000, st());
        assert_ne!(
            region(&ikea, 0, 0, 90, 18),
            region(&main(&mut ui, &third, T + 6000), 0, 0, 90, 18)
        );
        let back = snapshot(board, &mut sources, &mut deck, T + 9000, st());
        assert_ne!(
            region(&first, 0, 0, 90, 18),
            region(&main(&mut ui, &back, T + 9000), 0, 0, 90, 18)
        );
    }
}

#[test]
fn treatment_lock_and_countdown_never_collide_with_binding_or_the_bar() {
    for board in scene::products() {
        let (mut link, _) = product::session(board, product::settings());
        let mut air = sources();
        demand(&mut air, board, T);
        link.air = Some(air);
        let mut panel = product::panel(board);
        let mut set = product::settings();
        set.child_lock = true;
        let mut input = st();
        input.child_lock = true;
        input.functions.uv = true;
        input.functions.plasma = true;
        let mut view = Presentation::default();
        let rendered = snapshot(board, link.air.as_mut().unwrap(), &mut view, T, input);
        let with_icons = main(panel.ui(), &rendered, T + 300);
        let normal = main(
            &mut Ui::with_profile(Profile::for_product(board)),
            &st(),
            T + 300,
        );
        assert_eq!(
            region(&with_icons, 0, 0, 36, 16),
            region(&normal, 0, 0, 36, 16)
        );
        assert!(region(&with_icons, 97, 0, 97, 16).iter().all(|&v| v == 0));
        assert!(region(&with_icons, 98, 0, 127, 16).iter().any(|&v| v != 0));
        let status = panel.status_from_link(T, &mut link, set, &Default::default());
        assert_eq!(status.pm25, Some(34));
        assert_eq!(status.secondary, Some(SecondaryReading::Coarse(39)));
        assert!(!panel.take_chirp());
        panel.ui().show_window(300, T);
        let timer = main(panel.ui(), &status, T + 300);
        assert_ne!(
            region(&timer, 98, 0, 127, 16),
            region(&with_icons, 98, 0, 127, 16)
        );
        assert_eq!(
            region(&timer, 82, 73, 102, 95),
            region(&main(panel.ui(), &input, T + 300), 82, 73, 102, 95)
        );
    }
}

#[test]
fn gas_controls_the_bar_while_pm1_and_standalone_pm10_are_telemetry() {
    for board in scene::products() {
        let mut sources = sources();
        assert!(sources.remove(PURIFIER));
        let monitor = 79;
        sources.register(monitor, "Test monitor", 0x0e).unwrap();
        let mut deck = Presentation::default();
        let mut panel = product::panel(board);
        let ui = panel.ui();
        sources
            .observe(
                T,
                observation(
                    monitor,
                    1,
                    [None, Some(800), Some(2000), Some(250), None, None],
                ),
            )
            .unwrap();
        let initial = snapshot(board, &mut sources, &mut deck, T, st());
        assert_eq!(sources.dominant().unwrap().channel, Channel::Pm25);
        let before = main(ui, &initial, T + 160);
        sources
            .observe(
                T + 500,
                observation(monitor, 2, [None, None, None, Some(2000), None, None]),
            )
            .unwrap();
        let selected = snapshot(board, &mut sources, &mut deck, T + 500, st());
        let driver = sources.dominant().unwrap();
        assert_eq!((driver.id, driver.channel), (monitor, Channel::Tvoc));
        assert_eq!(selected.pm25, Some(34));
        let after = main(ui, &selected, T + 660);
        assert_eq!(
            region(&before, 0, 18, 106, 68),
            region(&after, 0, 18, 106, 68)
        );
        assert!(region(&after, 98, 0, 127, 16).iter().any(|&v| v != 0));
    }
}
