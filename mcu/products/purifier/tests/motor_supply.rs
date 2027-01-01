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
        drive: Drive::Timer(za1::motor::drive(vb4::PRODUCT.board)),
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
