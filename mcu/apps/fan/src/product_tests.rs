//! Test-only combinations. They never enter either product registry.
use super::{Climate, Demand, Fan, Mode, PanelAction, Speed};
use crate::products::{
    ALL, Controls, Panel, ProductSpec, za3::PRODUCT as ZA3, za4::PRODUCT as ZA4,
    za5::PRODUCT as ZA5,
};
use appliance::{Evidence, Execution, Identity};
use smartmi_link::{Dialect, Link, Properties, Protocol, Value, code};

#[test]
fn product_and_reference_identities_are_separate_from_board_identifiers() {
    assert_eq!(ALL, [&ZA3, &ZA4, &ZA5]);
    for (product, model, dialect, versions) in [
        (&ZA3, "zhimi.fan.za3", Dialect::Legacy, &["0013"][..]),
        (
            &ZA4,
            "zhimi.fan.za4",
            Dialect::Legacy,
            &["0013", "0014"][..],
        ),
        (
            &ZA5,
            "zhimi.fan.za5",
            Dialect::Numeric,
            &["0018", "0024"][..],
        ),
    ] {
        let protocol = Fan::new(product).protocol();
        assert_eq!(protocol.model, model);
        assert_eq!(protocol.dialect, dialect);
        assert_eq!(product.execution, Execution::Cooperative);
        assert!(product.board.id.starts_with("provisional-"));
        assert_eq!(protocol.revisions.len(), versions.len());
        for version in versions {
            assert!(protocol.reference(version).is_some());
        }
        assert!(protocol.reference("0000").is_none());
    }
    let mut fan = Fan::new(&ZA4);
    let unrelated = ZA3.protocol.reference("0013").unwrap();
    assert!(!fan.restore_settings_for(unrelated, fan.settings()));
}

#[test]
fn a_new_product_on_an_existing_board_uses_its_own_numeric_contract() {
    const FAN: ProductSpec = ProductSpec {
        identity: Identity {
            id: "fixture",
            name: "Synthetic fan",
            model_number: Evidence::Unknown,
        },
        protocol: Protocol {
            model: "fixture.fan",
            ..ZA5.protocol
        },
        board: ZA3.board,
        ..ZA5
    };
    let mut fan = Fan::new(&FAN);
    let mut link = Link::new(fan.protocol());
    assert_eq!(link.poll(0).unwrap().as_bytes(), b"model fixture.fan\r");
    for &byte in b"ok\r" {
        assert!(link.receive(byte, 1, &mut fan).is_none());
    }
    assert_eq!(link.poll(201).unwrap().as_bytes(), b"get_down\r");
    let reply = b"down set_properties 6 8 61\r"
        .iter()
        .find_map(|&byte| link.receive(byte, 202, &mut fan));
    assert_eq!(reply.unwrap().as_bytes(), b"result 6 8 0\r");
    assert!(matches!(
        fan.demand(),
        Demand::On {
            speed: Speed::Percent(61),
            mode: Mode::Straight,
            ..
        }
    ));
    fan.observe_climate(Climate::new(220, 58));
    assert_eq!(fan.read_numeric(7, 1), Err(code::FAILED));
    assert!(fan.panel(PanelAction::Swing).is_some());
    assert!(!ALL.contains(&&FAN));
}

#[test]
fn switching_panel_inputs_does_not_change_radio_speed_or_restart_preferences() {
    const HELD_STOP: ProductSpec = ProductSpec {
        controls: Controls {
            panel: Panel::LockableStop,
            ..ZA5.controls
        },
        ..ZA5
    };
    let mut fan = Fan::new(&HELD_STOP);
    let mut original = Fan::new(&ZA5);
    for unit in [&mut fan, &mut original] {
        unit.write_numeric(6, 8, Value::Int(44)).unwrap();
        unit.write_numeric(3, 1, Value::Bool(true)).unwrap();
        unit.observe_climate(Climate::new(200, 0));
        assert_eq!(unit.read_numeric(7, 1), Ok(Value::Int(0)));
    }
    assert_eq!(fan.settings(), original.settings());
    assert_eq!(fan.demand(), original.demand());
    assert!(fan.panel(PanelAction::Stop).is_none());
    assert!(original.panel(PanelAction::Stop).is_some());
    fan.write_numeric(3, 1, Value::Bool(false)).unwrap();
    assert!(fan.sample_held_stop(true).is_some());
    assert_eq!(fan.demand(), Demand::Off);
}

#[test]
fn a_board_revision_keeps_the_product_preferences() {
    const REWIRED: ProductSpec = ProductSpec {
        board: ZA4.board,
        ..ZA3
    };
    let mut saved = Fan::new(&ZA3);
    saved.write_legacy("fan_level", Value::Int(4)).unwrap();
    let mut unit = Fan::new(&REWIRED);
    unit.restore_untouched(&saved, 0);
    assert_eq!(unit.settings(), saved.settings());
    assert_eq!(unit.demand(), Demand::Off);
}

#[test]
fn replacing_only_the_wind_presets_changes_only_speed_conversion() {
    use crate::products::wind::Gear;
    const THREE_GEARS: ProductSpec = ProductSpec {
        gears: &[
            Gear {
                upper_percent: 30,
                preset_percent: 11,
            },
            Gear {
                upper_percent: 70,
                preset_percent: 48,
            },
            Gear {
                upper_percent: 100,
                preset_percent: 82,
            },
        ],
        ..ZA5
    }
    .checked();
    let mut fan = Fan::new(&THREE_GEARS);
    assert_eq!(fan.read_numeric(6, 8), Ok(Value::Int(11)));
    assert_eq!(fan.write_numeric(2, 2, Value::Int(4)), Err(code::BAD_VALUE));
    assert_eq!(fan.demand(), Demand::Off);
    fan.write_numeric(6, 8, Value::Int(71)).unwrap();
    assert_eq!(fan.read_numeric(2, 2), Ok(Value::Int(3)));
    assert_eq!(fan.read_numeric(6, 8), Ok(Value::Int(71)));
    let mut invalid = fan.settings();
    invalid[..2].copy_from_slice(&[0, 4]);
    assert!(!fan.restore_settings(invalid));
    assert!(fan.panel(PanelAction::Speed).is_some());
    assert_eq!(fan.read_numeric(6, 8), Ok(Value::Int(11)));
    assert_eq!(fan.read_numeric(2, 5), Ok(Value::Int(120)));
}

#[test]
#[should_panic(expected = "fan preset lies outside its gear range")]
fn a_preset_cannot_map_back_to_another_gear() {
    use crate::products::wind::Gear;
    ProductSpec {
        gears: &[
            Gear {
                upper_percent: 50,
                preset_percent: 51,
            },
            Gear {
                upper_percent: 100,
                preset_percent: 100,
            },
        ],
        ..ZA3
    }
    .checked();
}
