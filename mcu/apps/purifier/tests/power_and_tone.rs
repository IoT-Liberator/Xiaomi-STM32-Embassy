//! Operator feedback through complete control passes, including deferred shutdown.
use product_inputs::Model;
use purifier::{Appliance, DEFAULTS, Feedback};
use purifier_core::{Request, Settings};
use purifier_profiles::tone::Tone;

fn running(model: Model, buzzer: bool) -> Appliance {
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
    for model in [Model::Meb1, Model::Mb5, Model::Vb4, Model::Za1] {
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
                assert!(!unit.settings().power);
            }
        }
    }
}

#[test]
fn an_explicit_power_off_keeps_its_own_feedback() {
    for model in Model::ALL {
        let mut unit = running(model, true);
        unit.controller_mut()
            .apply(Request::SetPower(false))
            .unwrap();
        let tone = unit.control(10, 0, Feedback::default()).outputs.tone;
        assert_eq!(
            tone,
            matches!(model, Model::Meb1 | Model::Mb5 | Model::Vb4).then_some(Tone::Down),
            "{model:?}"
        );
    }
}
