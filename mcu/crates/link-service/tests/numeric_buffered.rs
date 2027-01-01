//! A numeric wire schema on the buffered controller and UART.
mod common;

use common::{ctl, deliver_down, fw, pull};
use link_service::{HostLink, Identity, LINE_OUT, Snapshot};
use purifier_core::{Controller, Mode};
use purifier_profiles::numeric::{NumericProperties, PropertyLayout, RadioInfo};
use purifier_profiles::wire::Product;
const MB3: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(purifier_profiles::Model::Mb3.expect_buffered());

static DIRECT: Product = Product {
    wire: NumericProperties {
        properties: PropertyLayout::DirectRpm,
        radio_id: "zhimi.airpurifier.mb4",
        ble: (2819, 1234),
        poll_ms: 140,
        radio_info: RadioInfo::Clock,
    }
    .bind(MB3.model.product()),
    ..MB3
};
static INDEXED: Product = Product {
    wire: NumericProperties {
        properties: PropertyLayout::Indexed,
        radio_id: "zhimi.airp.rmb1",
        ble: (5251, 58),
        poll_ms: 200,
        radio_info: RadioInfo::Country,
    }
    .bind(MB3.model.product()),
    ..MB3
};

fn session(product: &'static Product, model: &[u8], ble: &[u8]) -> (HostLink, Controller) {
    let identity = Identity {
        fw: fw(),
        ..Identity::default()
    };
    let mut link = HostLink::with_product(identity, 0, product);
    let mut controller = Controller::for_profile(
        ctl().settings(),
        product.speeds,
        purifier_core::BRIGHTNESS_MAX,
    )
    .unwrap();
    for line in [model, b"mcu_version 0100\r", ble] {
        assert_eq!(pull(&mut link, &controller, 0), line);
        link.on_bytes(0, b"ok\r", &mut controller);
    }
    (link, controller)
}

fn ask(link: &mut HostLink, ctl: &mut Controller, now: &mut u64, down: &[u8]) -> Vec<u8> {
    deliver_down(link, ctl, now, down);
    let mut out = [0; LINE_OUT];
    let sensors = Snapshot {
        motor: Some(link_service::MotorSpeeds {
            rpm: 563,
            target_rpm: 1200,
        }),
        ..Snapshot::default()
    };
    link.poll_tx(*now, ctl.settings(), sensors, &mut out)
        .unwrap()
        .to_vec()
}

#[test]
fn direct_numeric_identity_writes_rpm_and_reads_measured_rpm_separately() {
    let (mut link, mut ctl) = session(
        &DIRECT,
        b"model zhimi.airpurifier.mb4\r",
        b"ble_config set 2819 1234\r",
    );
    let mut now = 0;
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down set_properties 2 1 true 2 4 2 9 3 937\r"
        ),
        b"result 2 1 0 2 4 0 9 3 0\r"
    );
    assert!(ctl.settings().power);
    assert_eq!(ctl.settings().mode, Mode::Favorite);
    assert_eq!(ctl.favorite_rpm(), Some((937, false)));
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down get_properties 2 1 2 4 2 2 9 3 9 1\r"
        ),
        b"result 2 1 0 true 2 4 0 2 2 2 0 null 9 3 0 937 9 1 0 563\r"
    );
    assert_eq!(
        ask(&mut link, &mut ctl, &mut now, b"down get_properties 91 1\r"),
        b"result 91 1 0 1\r"
    );
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down range_get 91 62 9 3 1\r"
        ),
        b"result 91 62 0 \"1,9,3,1,300,2200,1,0\"\r"
    );
    assert_eq!(ctl.favorite_rpm(), Some((937, false)));
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down set_properties 9 3 299 9 3 2201\r"
        ),
        b"result 9 3 -4005 9 3 -4005\r"
    );
    assert_eq!(ctl.favorite_rpm(), Some((937, false)));
}

#[test]
fn indexed_numeric_identity_rejects_the_direct_rpm_address() {
    let (mut link, mut ctl) = session(
        &INDEXED,
        b"model zhimi.airp.rmb1\r",
        b"ble_config set 5251 0058\r",
    );
    let mut now = 0;
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down set_properties 9 11 3 9 3 937\r"
        ),
        b"result 9 11 0 9 3 -4003\r"
    );
    assert_eq!(ctl.settings().favorite_level, 3);
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down get_properties 9 11 9 3\r"
        ),
        b"result 9 11 0 3 9 3 -4001\r"
    );
}

#[test]
fn headless_numeric_appliance_does_not_confirm_display_commands() {
    static HEADLESS: Product = Product {
        wire: DIRECT.wire.with_display(false),
        ..DIRECT
    };
    let (mut link, mut ctl) = session(
        &HEADLESS,
        b"model zhimi.airpurifier.mb4\r",
        b"ble_config set 2819 1234\r",
    );
    let mut now = 0;
    let before = ctl.settings().brightness;
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down set_properties 7 2 2 2 4 2\r"
        ),
        b"result 7 2 -4003 2 4 0\r"
    );
    assert_eq!(ctl.settings().brightness, before);
    assert_eq!(ctl.settings().mode, Mode::Favorite);
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down get_properties 7 2 91 1\r"
        ),
        b"result 7 2 -4001 91 1 0 1\r"
    );
    let reply = ask(&mut link, &mut ctl, &mut now, b"down get_properties 91 2\r");
    let reply = std::str::from_utf8(&reply).unwrap();
    let capabilities: u16 = reply
        .strip_prefix("result 91 2 0 ")
        .unwrap()
        .trim_end()
        .parse()
        .unwrap();
    assert_eq!(capabilities & miio_device::capabilities::PAIRING_CODE, 0);
    assert!(
        !link.request_commissioning(),
        "no pairing panel on this binding"
    );
    assert_eq!(
        capabilities & miio_device::capabilities::WINDOW_INDICATOR,
        0
    );
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down set_properties 91 20 \"180\"\r"
        ),
        b"result 91 20 -4003\r"
    );
    assert_ne!(capabilities & miio_device::capabilities::IDENTIFY, 0);
    link.air = Some(external_air::Sources::new());
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down air_set 91 53 \"010000000100000000\"\r"
        ),
        b"result 91 53 0\r"
    );
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down air_set 91 59 \"010000000200000001\"\r"
        ),
        b"result 91 59 -4004\r"
    );
    assert_eq!(
        ask(
            &mut link,
            &mut ctl,
            &mut now,
            b"down set_properties 91 20 \"discard\"\r"
        ),
        b"result 91 20 -4003\r"
    );
}

#[test]
fn numeric_slot_exchanges_use_the_declared_poll_period() {
    for (product, model, ble, period) in [
        (
            &DIRECT,
            &b"model zhimi.airpurifier.mb4\r"[..],
            &b"ble_config set 2819 1234\r"[..],
            140,
        ),
        (
            &INDEXED,
            &b"model zhimi.airp.rmb1\r"[..],
            &b"ble_config set 5251 0058\r"[..],
            200,
        ),
    ] {
        let (mut link, mut ctl) = session(product, model, ble);
        assert_eq!(pull(&mut link, &ctl, 0), b"get_down\r");
        link.on_bytes(1, b"down none\r", &mut ctl);
        assert_ne!(pull(&mut link, &ctl, period - 1), b"get_down\r");
        assert_eq!(pull(&mut link, &ctl, period), b"get_down\r");
    }
}
