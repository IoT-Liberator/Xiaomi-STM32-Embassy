//! A 3H with its controller on the link, and the lines of its start. The tests of [`Front`] in this
//! directory share it; not each of them uses all of it.
#![allow(dead_code)]

use link_service::{Front, FwVersion, Identity, LINE_OUT, Snapshot};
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

pub fn front() -> Front {
    Front::new(
        Identity {
            fw: fw(),
            image: None,
            uid: None,
            last_stop: None,
        },
        0,
        purifier_profiles::Model::Mb3,
    )
}

pub fn pull(front: &mut Front, ctl: &Controller, now: u64) -> Vec<u8> {
    let mut out = [0u8; LINE_OUT];
    front
        .poll_tx(now, ctl.settings(), Snapshot::default(), &mut out)
        .unwrap_or_default()
        .to_vec()
}

pub fn identify(front: &mut Front, ctl: &mut Controller) {
    assert_eq!(pull(front, ctl, 0), b"model zhimi.airpurifier.mb3\r");
    front.on_bytes(1, b"ok\r", ctl);
    assert_eq!(pull(front, ctl, 1), b"ble_config set 1182 0100\r");
    front.on_bytes(1, b"ok\r", ctl);
    assert_eq!(pull(front, ctl, 1), b"mcu_version 0100\r");
    front.on_bytes(2, b"ok\r", ctl);
}

pub fn ready_to_poll(link: &mut Front, ctl: &mut Controller) {
    identify(link, ctl);
    assert_eq!(pull(link, ctl, 2), b"get_down\r");
}

/// Answer reports until the device polls again, then deliver one `down` line.
pub fn deliver_down(link: &mut Front, ctl: &mut Controller, now: &mut u64, line: &[u8]) {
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
