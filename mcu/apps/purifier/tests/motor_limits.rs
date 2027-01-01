//! Exercise the same RPM limits in host replay and on the interrupt executor.
use purifier_core::{Door, Drive, Inputs, Instant, motor::Safety, profile::Rpm};
use purifier_profiles::Model;

#[test]
fn the_safety_envelope_is_independent_of_favorite_and_auto_endpoints() {
    // The 3H starts at 97 whole Hz and permits 550 Hz. Neither the 390 RPM
    // Sleep calibration nor the 2150 RPM reference Favorite defines a limit.
    for (model, low, high) in [
        (Model::Mb3.expect_buffered(), 388, 2200),
        (Model::Meb1.expect_buffered(), 470, 1700),
        (Model::Mb5.expect_buffered(), 450, 2000),
        (Model::Vb4.expect_buffered(), 490, 1650),
        (Model::Za1.expect_buffered(), 420, 2150),
    ] {
        for (requested, expected) in [(1, low), (u16::MAX, high)] {
            let mut supervisor = purifier::supervisor(model);
            supervisor.request_speed(Rpm::new(requested));
            let out = supervisor.decide(
                Instant::from_millis(0),
                Inputs {
                    door: Door::Closed,
                    tach_pulses: 0,
                },
            );
            assert_eq!(
                out.drive,
                Drive::Run(Rpm::new(expected).unwrap()),
                "{model:?}"
            );
        }
    }
}
