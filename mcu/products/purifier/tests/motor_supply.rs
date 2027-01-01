//! Supply topology and drive calibration are independently selected.
use purifier_profiles::{
    Model,
    boards::MotorSupply,
    catalogue::{Product, mb3, mb4, mb4a, vb4, za1},
    motor::Drive,
};

#[test]
fn replacing_a_compatible_timer_profile_preserves_the_supply_contract() {
    let replacement = Product {
        drive: za1::PRODUCT.drive,
        ..vb4::PRODUCT
    };
    assert_eq!(replacement.check_bindings(), Ok(()));
    let before = vb4::PRODUCT.control(Model::Vb4.expect_buffered());
    let after = replacement.control(Model::Vb4.expect_buffered());
    assert_eq!(before.motor.codec, after.motor.codec);
    assert_ne!(before.motor.minimum_start_ms, after.motor.minimum_start_ms);
    assert_eq!(vb4::PRODUCT.board.motor_supply(), MotorSupply::Latched);
    assert_eq!(replacement.board.motor_supply(), MotorSupply::Latched);
    assert_eq!(za1::PRODUCT.board.motor_supply(), MotorSupply::Unswitched);
}

#[test]
fn swapping_the_radio_dialect_does_not_change_the_3c_drive_envelope() {
    for original in [&mb4::PRODUCT, &mb4a::PRODUCT] {
        let alternative = Product {
            protocol: mb3::PRODUCT.protocol,
            ..*original
        };
        let Drive::Pulse(pulse) = alternative.drive else {
            panic!("3C pulse drive")
        };
        // This declaration is deliberately not installable. The register
        // adapter does not implement the queued radio session.
        assert_ne!(
            alternative.protocol.radio_id(),
            original.protocol.radio_id()
        );
        assert_eq!(alternative.drive, original.drive);
        assert!(alternative.check_bindings().unwrap_err().contains("radio"));
        assert_eq!(pulse.limits.minimum.get(), 300);
        assert_eq!(pulse.limits.maximum.get(), 2200);
    }
}

#[test]
fn replacement_drive_uses_the_installed_timer_clock() {
    // Use the calibrated drive as declared, without rebuilding it by hand
    // for the new board. Both waveforms use one additional input clock.
    use purifier_core::profile::Rpm;
    for (product, model, drive, expected_psc) in [
        (vb4::PRODUCT, Model::Vb4, za1::PRODUCT.drive, 576),
        (za1::PRODUCT, Model::Za1, vb4::PRODUCT.drive, 960),
    ] {
        let swapped = Product { drive, ..product };
        assert_eq!(swapped.check_bindings(), Ok(()));
        let codec = swapped.control(model.expect_buffered()).motor.codec;
        let divider = codec.divider(Rpm::new(851).unwrap()).unwrap();
        assert_eq!(
            (divider.psc, divider.arr, divider.ccr),
            (expected_psc, 588, 293)
        );
    }
}
