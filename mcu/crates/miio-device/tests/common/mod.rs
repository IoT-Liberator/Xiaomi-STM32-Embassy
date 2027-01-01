//! A 3H on the link with ordinary readings, and the lines of its start. The tests of [`Device`] in
//! this directory share it; not each of them uses all of it.
#![allow(dead_code)]

mod v17_fixture;

use miio_device::{self, Device, DeviceState};

pub fn device() -> Device {
    device_with_version(*b"0100")
}

pub fn device_with_version(version: [u8; 4]) -> Device {
    Device::with_profile(0, version, &v17_fixture::V17_FIXTURE)
}

pub fn view() -> DeviceState {
    DeviceState {
        power: false,
        mode: 0,
        preset: 1,
        favorite: 0,
        pm25: Some(12),
        pm25_wide: false,
        pm25_h42_limit: None,
        humidity: Some(40),
        temp_deci: Some(215),
        fault: 0,
        filter_life: Some(80),
        filter_hours: Some(100),
        child_lock: false,
        brightness: 1,
        buzzer: true,
        motor_rpm: Some(390),
        motor_set_rpm: Some(388),
        door_open: false,
        model_state: miio_device::profile::ModelState::default(),
        v17: miio_device::V17Values::default(),
        service91: miio_device::Service91::default(),
    }
}

pub fn pull(device: &mut Device, now: u64, view: &DeviceState) -> Vec<u8> {
    let mut out = [0u8; 512];
    let n = device.poll_tx(now, view, &mut out);
    out[..n].to_vec()
}

pub fn identify(device: &mut Device, view: &DeviceState) {
    assert_eq!(pull(device, 0, view), b"model zhimi.airpurifier.mb3\r");
    device.push(1, b"ok\r");
    assert_eq!(pull(device, 1, view), b"ble_config set 1182 0100\r");
    device.push(1, b"ok\r");
    assert_eq!(pull(device, 1, view), b"mcu_version 0100\r");
    device.push(2, b"ok\r");
}

pub fn ready(device: &mut Device, view: &DeviceState) {
    identify(device, view);
    assert_eq!(pull(device, 2, view), b"get_down\r");
}

pub fn probe(device: &mut Device, view: &DeviceState, now: u64) {
    device.push(now, b"down get_properties 91 1\r");
    assert_eq!(pull(device, now, view), b"result 91 1 0 1\r");
    device.push(now, b"ok\r");
}
