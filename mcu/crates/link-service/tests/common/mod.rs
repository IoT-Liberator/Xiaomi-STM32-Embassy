//! A 3H with its controller on the link, and the lines of its start. The tests of [`HostLink`] in this
//! directory share it; not each of them uses all of it.
#![allow(dead_code)]

use link_service::{FwVersion, HostLink, Identity, LINE_OUT, Snapshot};
use purifier_core::{Controller, Mode, Settings};

pub fn fw() -> FwVersion {
    FwVersion {
        major: 0,
        minor: 1,
        patch: 0,
        build: 0,
    }
}

pub fn ctl() -> Controller {
    Controller::new(
        Settings {
            power: false,
            mode: Mode::Auto,
            fan_level: 1,
            favorite_level: 0,
            child_lock: false,
            buzzer: true,
            brightness: 1,
        },
        None,
    )
}

pub fn new_link() -> HostLink {
    HostLink::new(
        Identity {
            fw: fw(),
            image: None,
            uid: None,
            last_stop: None,
        },
        0,
        purifier_profiles::Model::Mb3.expect_buffered(),
    )
}

pub fn pull(link: &mut HostLink, ctl: &Controller, now: u64) -> Vec<u8> {
    let mut out = [0u8; LINE_OUT];
    link.poll_tx(now, ctl.settings(), Snapshot::default(), &mut out)
        .unwrap_or_default()
        .to_vec()
}

pub fn identify(link: &mut HostLink, ctl: &mut Controller) {
    assert_eq!(pull(link, ctl, 0), b"model zhimi.airpurifier.mb3\r");
    link.on_bytes(1, b"ok\r", ctl);
    assert_eq!(pull(link, ctl, 1), b"ble_config set 1182 0100\r");
    link.on_bytes(1, b"ok\r", ctl);
    assert_eq!(pull(link, ctl, 1), b"mcu_version 0100\r");
    link.on_bytes(2, b"ok\r", ctl);
}

pub fn ready_to_poll(link: &mut HostLink, ctl: &mut Controller) {
    identify(link, ctl);
    assert_eq!(pull(link, ctl, 2), b"get_down\r");
}

/// Answer reports until the device polls again, then deliver one `down` line.
pub fn deliver_down(link: &mut HostLink, ctl: &mut Controller, now: &mut u64, line: &[u8]) {
    loop {
        *now += 1_000;
        let asked = pull(link, ctl, *now);
        if asked == b"get_down\r" {
            break;
        }
        if !asked.is_empty() {
            link.on_bytes(*now, b"ok\r", ctl);
        }
    }
    link.on_bytes(*now, line, ctl);
}

/// Recognized V17 configuration with a valid filter lifetime.
pub fn eeprom_values() -> link_service::EepromValues {
    link_service::EepromValues {
        speeds: [2150, 1900, 1600, 1300, 770, 390, 2150],
        filter_max_h: 3500,
        aqi_good: 75,
        app_extra: 0,
        country: 44,
        temp_unit: 0,
        cola: [0; 32],
        hw_version: 0,
        i2c_errors: 0,
        use_time_s: 0,
        purify_volume: 0,
        aqi_sum: 0,
        aqi_samples: 0,
    }
}
