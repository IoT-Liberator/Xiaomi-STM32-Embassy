//! Exercise the same RPM limits in host replay and on the interrupt executor.
use product_inputs::BufferedModel;
use purifier_core::{Door, Drive, Inputs, Instant, motor::Safety, profile::Rpm};

#[test]
fn the_safety_envelope_is_independent_of_favorite_and_auto_endpoints() {
    // The 3H starts at 97 whole Hz and permits 550 Hz. Neither the 390 RPM
    // Sleep calibration nor the 2150 RPM reference Favorite defines a limit.
    for (model, low, high) in [
        (BufferedModel::Mb3, 388, 2200),
        (BufferedModel::Meb1, 470, 1700),
        (BufferedModel::Mb5, 450, 2000),
        (BufferedModel::Vb4, 490, 1650),
        (BufferedModel::Za1, 420, 2150),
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
