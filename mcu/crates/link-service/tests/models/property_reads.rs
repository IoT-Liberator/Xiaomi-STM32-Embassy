//! Factory GET replies with a blank settings prefix. Keep the controller's
//! fallback separate from what the radio sees before an explicit SET.
use super::{MB5, MEB1, VB4, ZA1, link_of, pull};

#[test]
fn v17_reports_the_clock_and_mapped_fields_keep_nominal_rpm() {
    let mut snap = super::running(1177);
    snap.motor.as_mut().unwrap().target_rpm = 1199;
    let mut link = crate::common::new_link();
    let mut ctl = crate::common::ctl();
    crate::common::ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(3, b"down get_properties 10 8 10 9\r", &mut ctl);
    assert_eq!(
        super::with_snapshot(&mut link, &ctl, 3, snap),
        "result 10 8 0 1177 10 9 0 1196\r"
    );
    for product in [&MB5, &VB4] {
        let (mut link, mut ctl) = link_of(product);
        link.on_bytes(3, b"down get_properties 9 1 9 4\r", &mut ctl);
        assert_eq!(
            super::with_snapshot(&mut link, &ctl, 3, snap),
            "result 9 1 0 1177 9 4 0 1199\r"
        );
    }
}

#[test]
fn extra_read_addresses_are_product_specific() {
    for (product, request, expected) in [
        (&MB5, "9 10 9 11", "9 10 0 -1 9 11 0 0"),
        (&VB4, "9 10 9 11", "9 10 0 -1 9 11 0 -1"),
        (&MEB1, "9 10 9 11", "9 10 0 0 9 11 0 0"),
        (
            &ZA1,
            "13 5 13 7 15 8 15 9",
            "13 5 0 1 13 7 0 1 15 8 0 0 15 9 0 0",
        ),
    ] {
        let (mut link, mut ctl) = link_of(product);
        link.on_bytes(
            1,
            format!("down get_properties {request}\r").as_bytes(),
            &mut ctl,
        );
        assert_eq!(
            String::from_utf8(pull(&mut link, &ctl, 1)).unwrap(),
            format!("result {expected}\r")
        );
    }
}

#[test]
fn elite_country_read_tracks_the_two_letter_radio_reply() {
    for (reply, expected) in [(b"EU\r".as_slice(), 17749), (b"country_code EU\r", 0)] {
        let (mut link, mut ctl) = link_of(&MEB1);
        link.on_bytes(1, b"down none\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, 2), b"mac\r");
        link.on_bytes(3, b"ok\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, 4), b"country_code\r");
        link.on_bytes(5, reply, &mut ctl);
        let mut now = 5;
        super::deliver_down(&mut link, &mut ctl, &mut now, b"down get_properties 9 11\r");
        assert_eq!(
            pull(&mut link, &ctl, now),
            format!("result 9 11 0 {expected}\r").as_bytes()
        );
    }
}

#[test]
fn erased_settings_affect_reads_only_until_the_first_valid_write() {
    for (product, request, erased, invalid, valid, initialized) in [
        (&MEB1, "14 1", "14 1 0 14", "14 1 15", "14 1 0", "14 1 0 0"),
        (
            &ZA1,
            "10 10",
            "10 10 0 14",
            "10 10 15",
            "10 10 0",
            "10 10 0 0",
        ),
        (
            &MB5,
            "9 2 9 5 14 1",
            "9 2 0 -1 9 5 0 12 14 1 0 -1",
            "9 2 -1 14 1 0",
            "9 5 0 14 1 1",
            "9 2 0 450 9 5 0 0 14 1 0 1",
        ),
        (
            &VB4,
            "9 2 9 5 14 1",
            "9 2 0 -1 9 5 0 12 14 1 0 -1",
            "15 1 12 14 1 0",
            "9 2 490 14 1 1",
            "9 2 0 490 9 5 0 0 14 1 0 1",
        ),
    ] {
        let (mut link, mut ctl) = link_of(product);
        let before = ctl.settings();
        let rpm = ctl.favorite_rpm();
        link.model_state.favorite_unset = true;
        link.model_state.favorite_rpm = rpm;
        link.model_state.unit_unset = matches!(
            product.model,
            purifier_profiles::BufferedModel::Mb5 | purifier_profiles::BufferedModel::Vb4
        );
        let read = format!("down get_properties {request}\r");
        let mut now = 1;
        link.on_bytes(now, read.as_bytes(), &mut ctl);
        assert_eq!(
            String::from_utf8(pull(&mut link, &ctl, now)).unwrap(),
            format!("result {erased}\r")
        );
        for (write, expected) in [(invalid, erased), (valid, initialized)] {
            link.on_bytes(now, b"ok\r", &mut ctl);
            super::deliver_down(
                &mut link,
                &mut ctl,
                &mut now,
                format!("down set_properties {write}\r").as_bytes(),
            );
            let response = String::from_utf8(pull(&mut link, &ctl, now)).unwrap();
            let status = if write == invalid { "-4005" } else { "0" };
            assert!(response.starts_with("result "));
            assert_eq!(
                response.split_whitespace().count(),
                write.split_whitespace().count() + 1,
            );
            for result in response.split_whitespace().skip(3).step_by(3) {
                assert_eq!(result, status);
            }
            link.on_bytes(now, b"ok\r", &mut ctl);
            super::deliver_down(&mut link, &mut ctl, &mut now, read.as_bytes());
            assert_eq!(
                String::from_utf8(pull(&mut link, &ctl, now)).unwrap(),
                format!("result {expected}\r")
            );
            assert_eq!(ctl.settings(), before);
            assert_eq!(ctl.favorite_rpm(), rpm);
        }
    }
}
