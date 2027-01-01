//! A second humidity profile exercises the same control and storage paths.
use super::{Decision, Humidifier, Observations};
use crate::products::{ALL, Limits, ProductSpec, ca4::PRODUCT as CA4};
use appliance::{Evidence, Identity};
use smartmi_link::{Link, Properties, Protocol, Value, code};

const SMALL_TANK: ProductSpec = ProductSpec {
    identity: Identity {
        id: "fixture",
        name: "Synthetic humidifier",
        model_number: Evidence::Unknown,
    },
    protocol: Protocol {
        model: "fixture.humidifier",
        ..CA4.protocol
    },
    limits: Limits {
        max_humidity: 72,
        max_water_raw: 63,
        ..CA4.limits
    },
    ..CA4
};

#[test]
fn the_same_limits_apply_to_commands_restore_observations_and_control() {
    assert_eq!(ALL, [&CA4]);
    let mut unit = Humidifier::new(&SMALL_TANK);
    let mut link = Link::new(unit.protocol());
    assert_eq!(
        link.poll(0).unwrap().as_bytes(),
        b"model fixture.humidifier\r"
    );
    unit.write_numeric(2, 6, Value::Int(72)).unwrap();
    assert_eq!(
        unit.write_numeric(2, 6, Value::Int(73)),
        Err(code::BAD_VALUE)
    );
    let mut invalid = unit.settings();
    invalid[0] = 73;
    assert!(!unit.restore_settings(invalid));
    unit.write_numeric(2, 1, Value::Bool(true)).unwrap();
    for water_level in [64, 63] {
        unit.observe(Observations {
            water_level: Some(water_level),
            relative_humidity_percent: Some(72),
            fault_code: Some(0),
            ..Observations::default()
        });
        if water_level == 64 {
            assert_eq!(unit.read_numeric(2, 7), Err(code::FAILED));
            assert_eq!(unit.decision(), Decision::Unavailable);
        } else {
            assert_eq!(unit.read_numeric(2, 7), Ok(Value::Int(63)));
            assert_eq!(unit.decision(), Decision::AtTarget);
        }
    }
}

#[test]
fn reconnect_cannot_alias_a_different_product_using_the_same_board() {
    let mut saved = Humidifier::new(&CA4);
    saved.write_numeric(2, 6, Value::Int(80)).unwrap();
    let mut live = Humidifier::new(&SMALL_TANK);
    let before = live;
    live.restore_untouched(&saved, 0);
    assert_eq!(live.settings(), before.settings());
}

#[test]
#[should_panic(expected = "humidifier requires numeric MIoT properties")]
fn a_humidifier_cannot_claim_support_for_named_commands() {
    ProductSpec {
        protocol: Protocol {
            dialect: smartmi_link::Dialect::Legacy,
            ..CA4.protocol
        },
        ..CA4
    }
    .checked();
}

#[test]
fn neither_application_accepts_a_reference_from_the_other_family() {
    let foreign = CA4.protocol.reference("0017").unwrap();
    for product in fan::products::ALL {
        let mut unit = fan::Fan::new(product);
        let before = unit.settings();
        assert!(!unit.restore_settings_for(foreign, before));
        assert_eq!(unit.settings(), before);
        for revision in product.protocol.revisions {
            let other = product.protocol.reference(revision.version).unwrap();
            assert!(Humidifier::for_revision(&CA4, other).is_none());
        }
    }
}
