//! Command polls with the factory radio and with a service 91 host.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use miio_device::{Device, DeviceState, LINE_MAX, REPLY_MS};
use purifier_profiles::Model;
use purifier_profiles::wire::Product;
const MB3: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb3.expect_buffered());
const MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
const MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
const VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
const ZA1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Za1.expect_buffered());

fn pull(device: &mut Device, now: u64, view: &DeviceState) -> Vec<u8> {
    let mut out = [0; LINE_MAX + 1];
    let len = device.poll_tx(now, view, &mut out);
    out[..len].to_vec()
}

fn first_poll(product: &'static Product, view: &DeviceState) -> Device {
    let mut device = Device::with_profile(0, *b"0100", &product.wire);
    for _ in 0..4 {
        let line = pull(&mut device, 0, view);
        if line == b"get_down\r" {
            return device;
        }
        assert!(
            line.starts_with(b"echo ")
                || line.starts_with(b"model ")
                || line.starts_with(b"ble_config ")
                || line.starts_with(b"mcu_version ")
        );
        device.push(0, b"ok\r");
    }
    assert_eq!(pull(&mut device, 0, view), b"get_down\r");
    device
}

fn answer_unsolicited(device: &mut Device, now: u64, view: &DeviceState) {
    loop {
        let line = pull(device, now, view);
        let answer: &[u8] = match line.as_slice() {
            b"" => return,
            b"net\r" => b"offline\r",
            b"mac\r" => b"020000000001\r",
            b"country_code\r" => b"EU\r",
            _ => {
                assert!(line.starts_with(b"properties_changed "));
                b"ok\r"
            }
        };
        device.push(now, answer);
    }
}

#[test]
fn the_factory_poll_waits_for_the_products_observed_period() {
    for (product, idle_ms, active_ms) in [
        (&MB3, 180, 180),
        (&MEB1, 200, 216),
        (&MB5, 140, 140),
        (&VB4, 140, 140),
        (&ZA1, 400, 400),
    ] {
        for (power, interval) in [(false, idle_ms), (true, active_ms)] {
            let view = DeviceState {
                power,
                ..DeviceState::default()
            };
            let mut device = first_poll(product, &view);
            device.push(1, b"down none\r");
            answer_unsolicited(&mut device, 1, &view);
            answer_unsolicited(&mut device, interval - 1, &view);
            assert_eq!(
                pull(&mut device, interval, &view),
                b"get_down\r",
                "{} power={power}",
                product.wire.model
            );
        }
    }
}

#[test]
fn a_probe_switches_to_the_extension_period_and_keeps_the_reply_timeout() {
    let view = DeviceState::default();
    for product in [&MB5, &ZA1] {
        let mut device = first_poll(product, &view);
        device.push(1, b"down get_properties 91 1\r");
        assert_eq!(pull(&mut device, 1, &view), b"result 91 1 0 1\r");
        device.push(2, b"ok\r");
        answer_unsolicited(&mut device, 2, &view);
        answer_unsolicited(&mut device, 199, &view);
        assert_eq!(pull(&mut device, 200, &view), b"get_down\r");
        assert_eq!(device.next_deadline_ms(), 200 + REPLY_MS);
        assert!(pull(&mut device, 200 + REPLY_MS - 1, &view).is_empty());
        assert_eq!(pull(&mut device, 200 + REPLY_MS, &view), b"get_down\r");
    }
}

#[test]
fn an_acknowledged_command_occupies_its_own_factory_slot() {
    // Measured get_down to next get_down with one result in between.
    for (product, interval) in [
        (&MB3, 280),
        (&MEB1, 300),
        (&MB5, 140),
        (&VB4, 240),
        (&ZA1, 500),
    ] {
        let view = DeviceState::default();
        let mut device = first_poll(product, &view);
        device.push(1, b"down get_properties 2 1\r");
        assert!(pull(&mut device, 1, &view).starts_with(b"result 2 1 0 "));
        device.push(2, b"ok\r");
        answer_unsolicited(&mut device, 2, &view);
        answer_unsolicited(&mut device, interval - 1, &view);
        assert_eq!(
            pull(&mut device, interval, &view),
            b"get_down\r",
            "{}",
            product.wire.model
        );
    }
}
