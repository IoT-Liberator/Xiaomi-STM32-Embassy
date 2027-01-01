//! Operator feedback through complete control passes, including deferred shutdown.
use product_inputs::BufferedModel;
use purifier::{Appliance, DEFAULTS, Feedback};
use purifier_core::{Request, Settings};
use purifier_profiles::Model;
use purifier_profiles::tone::Tone;

fn running(model: BufferedModel, buzzer: bool) -> Appliance {
    let mut unit = Appliance::new(model, Default::default(), 0);
    unit.restore(Some(Settings {
        power: true,
        buzzer,
        ..DEFAULTS
    }));
    unit.control(0, 0, Feedback::default());
    assert!(unit.settings().power);
    unit
}

#[test]
fn a_deferred_contact_stop_leaves_the_opening_chime_playing() {
    for model in BufferedModel::all() {
        for buzzer in [true, false] {
            for held in [true, false] {
                let mut unit = running(model, buzzer);
                let mut tick =
                    |ms, contact| unit.control(ms, contact, Feedback::default()).outputs.tone;
                assert_eq!(tick(10, 1), buzzer.then_some(Tone::Open), "{model:?}");
                if held {
                    assert_eq!(
                        tick(20, 1),
                        None,
                        "{model:?} automatic OFF interrupted Open"
                    );
                    assert_eq!(tick(30, 1), None);
                }
                assert_eq!(tick(40, 0), buzzer.then_some(Tone::Closed), "{model:?}");
                assert_eq!(tick(50, 0), None);
                // Only an immediate cancellation removes demand on a short edge.
                let cancelled = matches!(
                    purifier::motor(model).open,
                    purifier_profiles::motor::OpeningPolicy::StopOnEdge
                );
                assert_eq!(unit.settings().power, !cancelled);
            }
        }
    }
}

#[test]
fn an_explicit_power_off_keeps_its_own_feedback() {
    for model in BufferedModel::all() {
        let mut unit = running(model, true);
        unit.controller_mut()
            .apply(Request::SetPower(false))
            .unwrap();
        let tone = unit.control(10, 0, Feedback::default()).outputs.tone;
        assert_eq!(tone, Some(Tone::Down), "{model:?}");
    }
}

#[test]
fn reset_feedback_tracks_the_actual_account_before_and_after_door_closure() {
    const MB3: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Mb3.expect_buffered());
    use purifier_ui::{
        Effect, Note, Overlay,
        keys::{Input, Key},
        panel::ProductPanel,
    };
    const UID: [u8; 7] = [1; 7];
    const SECONDS: u32 = 350 * 3600;
    for mirror in [None, Some(true), Some(false)] {
        let mut unit = running(Model::Mb3.expect_buffered(), true);
        if let Some(interrupted) = mirror {
            unit.restore_filter_mirror(Some(UID), SECONDS, interrupted);
        }
        let mut panel = ProductPanel::new(&MB3);
        let opened = unit.control(19_999, 1, Default::default());
        let settings = unit.settings();
        panel.status_from_link(19_999, unit.link_mut(), settings, &opened.snapshot);
        let mut resets = 0;
        for (now, event) in [
            (20_000, Input::Edge(Key::Back, true)),
            (23_000, Input::Tick),
            (25_000, Input::Tick),
            (25_000, Input::Edge(Key::Back, false)),
            (26_000, Input::Edge(Key::Touch, true)),
        ] {
            let (ctl, link) = unit.controls();
            let effects = panel.input(now, event, ctl, link, true, false);
            for effect in effects.iter() {
                if effect == Effect::ResetFilter {
                    unit.reset_filter();
                    resets += 1;
                }
            }
        }
        assert_eq!(resets, 1);
        let snap = unit.control(26_000, 1, Default::default()).snapshot;
        let settings = unit.settings();
        panel.status_from_link(26_000, unit.link_mut(), settings, &snap);
        let expected = if mirror == Some(false) {
            Note::FilterLife(100)
        } else {
            Note::FilterUnknown
        };
        assert_eq!(
            panel.ui().overlay(26_000),
            Some(Overlay::Note(expected)),
            "{mirror:?}"
        );
        unit.control(26_100, 0, Default::default());
        unit.tag_read(UID, SECONDS);
        let snap = unit.control(26_200, 0, Default::default()).snapshot;
        assert_eq!(unit.filter_use(), SECONDS);
        assert!(unit.pending_tag_write().is_none());
        let settings = unit.settings();
        panel.status_from_link(26_200, unit.link_mut(), settings, &snap);
        assert_eq!(
            panel.ui().overlay(26_200),
            Some(Overlay::Note(Note::FilterLife(90)))
        );
        assert_eq!(panel.ui().overlay(35_000), None);
    }
}
