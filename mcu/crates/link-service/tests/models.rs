//! The Elite, 4, 4 Pro and Smartmi through [`link_service::HostLink`]: each has its own addresses,
//! limits, events and extra functions.

mod common;
#[path = "models/continuity.rs"]
mod continuity;
#[path = "models/property_reads.rs"]
mod property_reads;

use common::{ctl, deliver_down, fw, pull};
use link_service::{HostLink, Identity, LINE_OUT, Snapshot};
use purifier_core::{Controller, Mode};
use purifier_profiles::Model;
use purifier_profiles::wire::Product;
static MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
static MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
static VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
static ZA1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Za1.expect_buffered());

fn link_of(p: &'static Product) -> (HostLink, Controller) {
    let mut link = HostLink::new(
        Identity {
            fw: fw(),
            ..Identity::default()
        },
        0,
        p.model,
    );
    let mut ctl =
        Controller::for_profile(ctl().settings(), p.speeds, purifier_core::BRIGHTNESS_MAX).unwrap();
    let lines: &[&[u8]] = match p.wire.model {
        "zhimi.airp.meb1" => &[
            b"echo off\r",
            b"model zhimi.airp.meb1\r",
            b"mcu_version 0100\r",
            b"ble_config set 7979 0100\r",
        ],
        "zhimi.airp.mb5" => &[
            b"model zhimi.airp.mb5\r",
            b"mcu_version 0100\r",
            b"ble_config set 5318 0100\r",
        ],
        "zhimi.airp.vb4" => &[
            b"model zhimi.airp.vb4\r",
            b"mcu_version 0100\r",
            b"ble_config set 4589 0100\r",
        ],
        "zhimi.airpurifier.za1" => &[
            b"model zhimi.airpurifier.za1\r",
            b"mcu_version 0100\r",
            b"ble_config set 1167 0100\r",
        ],
        _ => unreachable!(),
    };
    for line in lines {
        assert_eq!(pull(&mut link, &ctl, 0), *line);
        link.on_bytes(0, b"ok\r", &mut ctl);
    }
    assert_eq!(pull(&mut link, &ctl, 0), b"get_down\r");
    (link, ctl)
}

fn with_snapshot(link: &mut HostLink, ctl: &Controller, now: u64, snap: Snapshot) -> String {
    let mut out = [0; LINE_OUT];
    let bytes = link
        .poll_tx(now, ctl.settings(), snap, &mut out)
        .unwrap_or_default();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn running(rpm: u16) -> Snapshot {
    Snapshot {
        motor: Some(link_service::MotorSpeeds {
            rpm,
            target_rpm: 1200,
        }),
        ..Snapshot::default()
    }
}

#[test]
fn a_manual_level_selects_manual_on_4_and_4_pro_only_and_is_invalid_on_smartmi() {
    for p in [&MEB1, &MB5, &VB4, &ZA1] {
        let (mut link, mut ctl) = link_of(p);
        link.on_bytes(1, b"down set_properties 2 4 1 2 5 3\r", &mut ctl);
        let reply = pull(&mut link, &ctl, 1);
        let settings = ctl.settings();
        if p.speeds.manual_rpm.is_none() {
            assert_eq!(reply, b"result 2 4 -4003 2 5 -4005\r");
            assert_eq!((settings.mode, settings.fan_level), (Mode::Auto, 1));
        } else {
            assert_eq!(reply, b"result 2 4 0 2 5 0\r");
            let four = core::ptr::eq(p, &raw const MB5) || core::ptr::eq(p, &raw const VB4);
            let mode = if four { Mode::Manual } else { Mode::Sleep };
            assert_eq!((settings.mode, settings.fan_level), (mode, 3));
        }
    }
}

#[test]
fn the_4_pro_has_two_addresses_for_one_favorite_level_and_refuses_a_target_speed() {
    let (mut link, mut ctl) = link_of(&VB4);
    link.on_bytes(1, b"down set_properties 9 5 6 15 1 12 9 4 1200\r", &mut ctl);
    assert_eq!(
        pull(&mut link, &ctl, 1),
        b"result 9 5 0 15 1 -4005 9 4 -4002\r"
    );
    assert_eq!(ctl.settings().favorite_level, 6);
    assert_eq!(link.take_motor_speed(), None);
    let mut now = 1;
    for (set, level) in [
        (b"down set_properties 15 1 8\r".as_slice(), 8),
        (b"down set_properties 9 5 3\r", 3),
    ] {
        link.on_bytes(now, b"ok\r", &mut ctl);
        deliver_down(&mut link, &mut ctl, &mut now, set);
        assert!(pull(&mut link, &ctl, now).ends_with(b" 0\r"));
        assert_eq!(ctl.settings().favorite_level, level);
        link.on_bytes(now, b"ok\r", &mut ctl);
        deliver_down(
            &mut link,
            &mut ctl,
            &mut now,
            b"down get_properties 9 5 15 1 10 10\r",
        );
        assert_eq!(
            pull(&mut link, &ctl, now),
            format!("result 9 5 0 {level} 15 1 0 {level} 10 10 -4001\r").as_bytes()
        );
    }
}

#[test]
fn the_4_has_its_own_addresses_brightness_scale_and_order_of_reports() {
    let (mut link, mut ctl) = link_of(&MB5);
    link.on_bytes(
        1,
        b"down set_properties 2 1 true 13 2 0 6 1 false 9 5 12 15 1 3\r",
        &mut ctl,
    );
    assert_eq!(
        pull(&mut link, &ctl, 1),
        b"result 2 1 0 13 2 0 6 1 0 9 5 -4005 15 1 -4003\r"
    );
    assert!(ctl.settings().power);
    assert!(!ctl.settings().buzzer);
    assert_eq!(ctl.settings().brightness, 0);
    link.on_bytes(2, b"ok\r", &mut ctl);
    let mut now = 2;
    deliver_down(&mut link, &mut ctl, &mut now, b"down get_properties 91 1\r");
    assert_eq!(pull(&mut link, &ctl, now), b"result 91 1 0 1\r");
    link.on_bytes(now, b"ok\r", &mut ctl);
    let line = String::from_utf8(pull(&mut link, &ctl, now)).unwrap();
    assert!(
        line.starts_with("properties_changed 2 1 true 2 2 0 2 4 0 "),
        "{line:?}"
    );
    assert!(line.contains(" 13 2 0 "));
    assert!(line.contains(" 2 5 1 ") && line.contains(" 9 9 1 "));
    assert!(!line.contains(" 91 "));
}

#[test]
fn every_model_offers_service_91() {
    for p in [&MEB1, &MB5, &VB4, &ZA1] {
        let (mut link, mut ctl) = link_of(p);
        assert!(!link.extended());
        link.on_bytes(1, b"down get_properties 91 1 2 1 2 2\r", &mut ctl);
        assert!(!link.extended());
        assert_eq!(
            pull(&mut link, &ctl, 1),
            b"result 91 1 0 1 2 1 0 false 2 2 0 0\r"
        );
        assert!(link.extended());
    }
}

fn extended_link(p: &'static Product) -> (HostLink, Controller) {
    let (mut link, mut ctl) = link_of(p);
    link.on_bytes(1, b"down get_properties 91 1\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 1), b"result 91 1 0 1\r");
    link.on_bytes(1, b"ok\r", &mut ctl);
    (link, ctl)
}

#[test]
fn a_change_after_the_probe_is_reported_once_at_the_addresses_of_the_model() {
    for p in [&MEB1, &MB5, &VB4, &ZA1] {
        let (mut link, mut ctl) = extended_link(p);

        let first = with_snapshot(&mut link, &ctl, 2, running(2950));
        assert!(first.starts_with("properties_changed"));
        if std::ptr::eq(p, &ZA1) {
            assert!(first.contains(" 10 10 "));
        }
        link.on_bytes(3, b"ok\r", &mut ctl);
        let changed = with_snapshot(&mut link, &ctl, 4, running(3000));
        let rpm = if std::ptr::eq(p, &ZA1) {
            "10 11"
        } else {
            "9 1"
        };
        assert_eq!(changed, format!("properties_changed {rpm} 3000\r"));
        link.on_bytes(5, b"ok\r", &mut ctl);
        let repeated = with_snapshot(&mut link, &ctl, 6, running(3000));
        assert!(repeated.is_empty() || repeated.starts_with("properties_changed 91 "));
    }
    let (mut link, mut ctl) = extended_link(&MB5);

    let mut snap = running(800);
    assert!(with_snapshot(&mut link, &ctl, 2, snap).contains(" 9 4 1200 "));
    link.on_bytes(3, b"ok\r", &mut ctl);
    snap.motor.as_mut().unwrap().target_rpm = 1450;
    assert_eq!(
        with_snapshot(&mut link, &ctl, 4, snap),
        "properties_changed 9 4 1450\r"
    );
    link.on_bytes(5, b"ok\r", &mut ctl);
    snap.door_open = true;
    assert_eq!(
        with_snapshot(&mut link, &ctl, 6, snap),
        "properties_changed 9 6 true\r"
    );
}

#[test]
fn a_speed_above_3000_is_refused_on_smartmi_and_reported_on_the_4() {
    for (p, query, reply) in [
        (&ZA1, "down get_properties 10 11\r", "result 10 11 -4004\r"),
        (&MB5, "down get_properties 9 1\r", "result 9 1 0 3001\r"),
    ] {
        let (mut link, mut ctl) = link_of(p);
        link.on_bytes(1, query.as_bytes(), &mut ctl);
        assert_eq!(with_snapshot(&mut link, &ctl, 1, running(3001)), reply);
    }
}

#[test]
fn speed_mode_action_and_stall_event_do_not_mix_at_their_shared_address() {
    for p in [&MEB1, &MB5, &VB4] {
        let (mut link, mut ctl) = link_of(p);
        link.on_bytes(1, b"down get_properties 9 1 91 1\r", &mut ctl);
        assert_eq!(
            with_snapshot(&mut link, &ctl, 1, running(470)),
            "result 9 1 0 470 91 1 0 1\r"
        );
        link.on_bytes(2, b"ok\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, 201), b"get_down\r");
        link.on_bytes(202, b"down action 9 1\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, 202), b"result 9 1 0\r");
        assert_eq!(ctl.settings().mode, Mode::Sleep);
        link.on_bytes(203, b"ok\r", &mut ctl);
        for (now, latched, expect) in [
            (204, true, true),
            (206, true, false),
            (208, false, false),
            (210, true, true),
        ] {
            let reply = with_snapshot(
                &mut link,
                &ctl,
                now,
                Snapshot {
                    latched,
                    ..Snapshot::default()
                },
            );
            assert_eq!(reply == "event_occured 9 1\r", expect, "{reply:?}");
            if !reply.is_empty() {
                link.on_bytes(now + 1, b"ok\r", &mut ctl);
            }
        }
    }
}

#[test]
fn elite_and_4_pro_report_coarse_dust_as_an_index_never_as_pm10() {
    for profile in [&MEB1, &VB4] {
        let (mut link, mut ctl) = link_of(profile);
        link.model_state.coarse = Some(39);
        link.model_state.band = Some(4);
        link.on_bytes(1, b"down get_properties 3 4 3 8 3 9 91 11\r", &mut ctl);
        let snap = Snapshot {
            pm25: Some(20),
            ..Snapshot::default()
        };
        assert_eq!(
            with_snapshot(&mut link, &ctl, 1, snap),
            "result 3 4 0 20 3 8 0 39 3 9 0 4 91 11 -4004\r"
        );
    }
}

#[test]
fn each_model_takes_only_the_switches_it_has() {
    for p in [&MEB1, &MB5, &VB4, &ZA1] {
        let (mut link, mut ctl) = link_of(p);
        link.on_bytes(
            1,
            b"down set_properties 2 6 true 2 7 true 15 13 true 16 1 2\r",
            &mut ctl,
        );
        assert_eq!(link.model_state.plasma.on, std::ptr::eq(p, &MEB1));
        assert_eq!(link.model_state.uv, link.model_state.plasma.on);
        assert_eq!(link.model_state.gestures, std::ptr::eq(p, &ZA1));
        assert_eq!(link.model_state.fahrenheit, link.model_state.gestures);
        assert_eq!(
            link.model_state.ionizer,
            std::ptr::eq(p, &MB5) || std::ptr::eq(p, &VB4)
        );
    }
}

#[test]
fn a_factory_cloud_host_gets_power_deltas_and_reads_telemetry_on_demand() {
    for profile in [&MEB1, &ZA1] {
        let (mut link, mut ctl) = link_of(profile);
        link.on_bytes(1, b"down MIIO_net_change offline\r", &mut ctl);
        link.report_locked_touch();
        let mut now = 1;
        for (request, response) in [
            (b"mac\r".as_slice(), b"020000000001\r".as_slice()),
            (b"country_code\r", b"EU\r"),
            (b"net\r", b"offline\r"),
        ] {
            if request == b"mac\r" && std::ptr::eq(profile, &ZA1) {
                continue;
            }
            now += 1;
            assert_eq!(pull(&mut link, &ctl, now), request);
            link.on_bytes(now, response, &mut ctl);
        }
        assert!(pull(&mut link, &ctl, now + 1).is_empty());
        deliver_down(
            &mut link,
            &mut ctl,
            &mut now,
            b"down MIIO_net_change cloud\r",
        );
        assert!(with_snapshot(&mut link, &ctl, now, running(2950)).is_empty());
        ctl.apply(purifier_core::Request::SetPower(true)).unwrap();
        now += 1;
        assert!(with_snapshot(&mut link, &ctl, now, running(3000)).is_empty());
        now += if profile.model == MEB1.model { 200 } else { 20 };
        let mut delta = with_snapshot(&mut link, &ctl, now, running(3000));
        if delta == "get_down\r" {
            link.on_bytes(now, b"down none\r", &mut ctl);
            delta = with_snapshot(&mut link, &ctl, now, running(3000));
        }
        assert_eq!(delta, "properties_changed 2 1 true\r");
        link.on_bytes(now, b"ok\r", &mut ctl);
        assert!(with_snapshot(&mut link, &ctl, now + 1, running(2900)).is_empty());
        let rpm = if profile.model == MEB1.model {
            "9 1"
        } else {
            "10 11"
        };
        let read = format!("down get_properties {rpm}\r");
        deliver_down(&mut link, &mut ctl, &mut now, read.as_bytes());
        assert_eq!(
            with_snapshot(&mut link, &ctl, now, running(2900)),
            format!("result {rpm} 0 2900\r")
        );
        link.on_bytes(now, b"ok\r", &mut ctl);
        deliver_down(
            &mut link,
            &mut ctl,
            &mut now,
            b"down MIIO_net_change offline\r",
        );
        ctl.apply(purifier_core::Request::SetPower(false)).unwrap();
        link.report_locked_touch();
        assert!(pull(&mut link, &ctl, now + 1).is_empty());
    }
}

#[test]
fn a_single_setting_change_produces_a_single_field_on_a_factory_host() {
    let (mut link, mut ctl) = link_of(&MB5);
    link.on_bytes(1, b"down none\r", &mut ctl);
    assert!(pull(&mut link, &ctl, 1).is_empty());
    let mut now = 1;
    deliver_down(
        &mut link,
        &mut ctl,
        &mut now,
        b"down set_properties 6 1 false\r",
    );
    assert_eq!(pull(&mut link, &ctl, now), b"result 6 1 0\r");
    link.on_bytes(now, b"ok\r", &mut ctl);
    assert_eq!(
        pull(&mut link, &ctl, now),
        b"properties_changed 6 1 false\r"
    );
}

#[test]
fn pm10_and_coarse_are_independently_available_on_the_wire() {
    for profile in [&MEB1, &MB5, &VB4, &ZA1] {
        let cases = [
            (0x42, Some(0), None, "91 11 0 0", "91 15 -4004"),
            (0x43, None, None, "91 11 -4004", "91 15 -4004"),
            (0x44, Some(80), Some(39), "91 11 0 80", "91 15 0 39"),
            (0x44, None, None, "91 11 -4004", "91 15 -4004"),
        ];
        for (kind, pm10, coarse, pm10_reply, coarse_reply) in cases {
            let (mut link, mut ctl) = link_of(profile);
            link.model_state.coarse = coarse;
            let ids = if core::ptr::eq(profile, &raw const ZA1) {
                "91 11 91 15"
            } else {
                "3 8 91 11 91 15"
            };
            link.on_bytes(
                1,
                format!("down get_properties {ids}\r").as_bytes(),
                &mut ctl,
            );
            let snap = Snapshot {
                pm25: Some(20),
                particles: link_service::Particles {
                    pm10,
                    kind: Some(kind),
                    ..Default::default()
                },
                ..Snapshot::default()
            };
            let index = if core::ptr::eq(profile, &raw const MEB1)
                || core::ptr::eq(profile, &raw const VB4)
            {
                if coarse.is_some() {
                    "3 8 0 39 "
                } else {
                    "3 8 -4004 "
                }
            } else if core::ptr::eq(profile, &raw const MB5) {
                "3 8 -4001 "
            } else {
                ""
            };
            assert_eq!(
                with_snapshot(&mut link, &ctl, 1, snap),
                format!("result {index}{pm10_reply} {coarse_reply}\r"),
                "{} with header {kind:x}",
                profile.wire.model
            );
        }
    }
}

#[test]
fn oem_pm25_transforms_are_applied_at_the_wire_boundary() {
    for (profile, kind, measured, raw_pm25, wire) in [
        (&MEB1, 0x44, 900, Some(900), 600),
        (&MEB1, 0x43, 260, Some(300), 260),
        (&MEB1, 0x44, 0, None, 1),
        (&ZA1, 0x44, 0, None, 1),
        (&MB5, 0x42, 1, Some(1), 0),
        (&VB4, 0x42, 999, Some(999), 1000),
        (&VB4, 0x43, 60, None, 60),
    ] {
        let (mut link, mut ctl) = link_of(profile);
        let piid = if core::ptr::eq(profile, &raw const ZA1) {
            6
        } else {
            4
        };
        link.on_bytes(
            1,
            format!("down get_properties 3 {piid}\r").as_bytes(),
            &mut ctl,
        );
        let snap = Snapshot {
            pm25: Some(measured),
            raw_pm25,
            particles: link_service::Particles {
                kind: Some(kind),
                ..Default::default()
            },
            ..Snapshot::default()
        };
        assert_eq!(
            with_snapshot(&mut link, &ctl, 1, snap),
            format!("result 3 {piid} 0 {wire}\r"),
            "{} with header {kind:x} and PM2.5 {measured}",
            profile.wire.model
        );
    }
}

#[test]
fn standard_coarse_reappears_once_even_if_the_previous_report_is_acknowledged_late() {
    for profile in [&MEB1, &VB4] {
        let (mut link, mut ctl) = extended_link(profile);
        link.model_state.coarse = Some(39);
        let snap = Snapshot {
            particles: link_service::Particles {
                kind: Some(0x44),
                ..Default::default()
            },
            ..Snapshot::default()
        };
        let report = with_snapshot(&mut link, &ctl, 2, snap);
        assert!(report.contains(" 3 8 39"), "{report}");

        link.model_state.coarse = None;
        assert!(with_snapshot(&mut link, &ctl, 3, snap).is_empty());
        link.on_bytes(4, b"ok\r", &mut ctl);
        let report = with_snapshot(&mut link, &ctl, 5, snap);
        assert!(!report.contains(" 3 8 "), "{report}");
        if !report.is_empty() {
            link.on_bytes(5, b"ok\r", &mut ctl);
        }

        link.model_state.coarse = Some(39);
        assert_eq!(
            with_snapshot(&mut link, &ctl, 6, snap),
            "properties_changed 3 8 39\r"
        );
        link.on_bytes(6, b"ok\r", &mut ctl);
        assert!(!with_snapshot(&mut link, &ctl, 7, snap).contains(" 3 8 "));
    }
}

#[test]
fn factory_fault_codes_remain_specific_to_each_wire_encoding() {
    for profile in [&MEB1, &MB5, &VB4, &ZA1] {
        let (mut link, mut ctl) = link_of(profile);
        link.on_bytes(1, b"down get_properties 2 2 91 3\r", &mut ctl);
        let snap = Snapshot {
            latched: true,
            pm_fault: true,
            th_fault: true,
            ..Snapshot::default()
        };
        let expected = if core::ptr::eq(profile, &raw const ZA1) {
            "result 2 2 0 2 91 3 0 14\r"
        } else {
            "result 2 2 0 1 91 3 0 14\r"
        };
        assert_eq!(with_snapshot(&mut link, &ctl, 1, snap), expected);
    }
}
