//! Independent wire expectations for the handlers available to either UART.
use miio_device::{
    ParticleWords,
    service91_access::{self as access, Facilities, Property},
};

#[test]
fn handler_substitutions_change_only_their_own_capabilities() {
    let words = ParticleWords::default();
    let minimal = Facilities::default();
    let base = minimal.mask(false, words, false);
    assert_eq!(base, 576); // Identify, range queries.
    let pairing = Facilities {
        pairing_display: true,
        ..minimal
    };
    let air = Facilities {
        external_air: true,
        ..minimal
    };
    let diagnostics = Facilities {
        diagnostic_monitor: true,
        ..minimal
    };
    assert_eq!(pairing.base_mask() ^ base, 33);
    assert_eq!(air.base_mask() ^ base, 1280);
    assert_eq!(diagnostics.base_mask() ^ base, 128);
    assert_eq!(minimal.mask(true, words, false) ^ base, 2050);
    assert_eq!(minimal.mask(false, words, true) ^ base, 16);
    assert_eq!(pairing.write(20), Ok(Property::Pairing));
    assert_eq!(air.write(20), Err(-4003));
    assert_eq!(diagnostics.write(20), Err(-4003));
    assert_eq!(minimal.write(21), Ok(Property::Identify));
    for id in [43, 45] {
        assert_eq!(minimal.write(id), Err(-4003));
        assert_eq!(air.write(id), Err(-4003));
        assert_eq!(diagnostics.write(id), Ok(Property::DiagnosticSet));
    }
    for id in [60, 63] {
        assert_eq!(access::read(id, base), Err(-4004));
        assert!(access::read(id, air.base_mask()).is_ok());
    }
    for probed in [false, true] {
        for hold in [false, true] {
            assert!(!minimal.air_allowed(probed, hold));
            assert_eq!(air.air_allowed(probed, hold), probed && !hold);
        }
    }
}

#[test]
fn ordinary_operations_never_open_private_pages() {
    let features = Facilities {
        external_air: true,
        pairing_display: true,
        diagnostic_monitor: true,
    };
    for id in (0..=64).chain([u16::MAX]) {
        let read = access::read(id, features.base_mask()).map(|_| ());
        let write = features.write(id).map(|_| ());
        let expected_read = match id {
            1..=7 | 10..=17 | 30 | 60 | 63 => Ok(()),
            20 | 21 | 31..=33 | 40..=46 | 50..=59 => Err(-4004),
            _ => Err(-4001),
        };
        let expected_write = match id {
            20 | 21 | 31..=33 | 43 | 45 => Ok(()),
            1..=7 | 10..=17 | 30 | 40..=42 | 44 | 46 | 60 | 63 => Err(-4002),
            50..=59 => Err(-4004),
            _ => Err(-4003),
        };
        assert_eq!(read, expected_read, "GET 91:{id}");
        assert_eq!(write, expected_write, "SET 91:{id}");
    }
    assert_eq!(access::FAULT_REPORT, (91, 3));
    assert_eq!(access::CURVE_REPORT, (91, 30));
    assert_eq!(access::PARTICLE_REPORT_IDS, [(91, 10), (91, 11)]);
}
