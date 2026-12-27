//! Factory radios can miss an acknowledgement or restart while the MCU stays powered.
use super::{Controller, HostLink, MEB1, Product, Snapshot, ZA1, link_of, pull, with_snapshot};
use miio_device::{PEER_LOST_MS, POLL_MS, REPLY_MS};
use purifier_core::Request;

fn online(p: &'static Product) -> (HostLink, Controller) {
    let (mut link, mut ctl) = link_of(p);
    ctl.apply(Request::SetPower(true)).unwrap();
    link.on_bytes(1, b"down none\r", &mut ctl);
    if p.model == MEB1.model {
        assert_eq!(pull(&mut link, &ctl, 2), b"mac\r");
        link.on_bytes(3, b"020000000001\r", &mut ctl);
    }
    assert_eq!(pull(&mut link, &ctl, 4), b"country_code\r");
    link.on_bytes(5, b"EU\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 6), b"net\r");
    link.on_bytes(7, b"cloud\r", &mut ctl);
    assert!(pull(&mut link, &ctl, 8).starts_with(b"properties_changed 2 1 true "));
    link.on_bytes(9, b"ok\r", &mut ctl);
    assert!(pull(&mut link, &ctl, 9).is_empty());
    (link, ctl)
}

fn elite_opening() -> (HostLink, Controller) {
    let (mut link, mut ctl) = online(&MEB1);
    let open = Snapshot {
        door_open: true,
        ..Snapshot::default()
    };
    assert!(with_snapshot(&mut link, &ctl, 10, open).is_empty());
    ctl.apply(Request::SetPower(false)).unwrap();
    assert_eq!(pull(&mut link, &ctl, 11), b"properties_changed 2 1 false\r");
    (link, ctl)
}

#[test]
fn a_missing_off_ack_does_not_starve_the_event_or_the_command_poll() {
    let (mut link, mut ctl) = elite_opening();
    let now = 11 + REPLY_MS;
    assert_eq!(pull(&mut link, &ctl, now), b"event_occured 9 4\r");
    link.on_bytes(now, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, now), b"get_down\r");
    link.on_bytes(now, b"down get_properties 2 1\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, now), b"result 2 1 0 false\r");
}

#[test]
fn an_immediate_restart_cannot_hold_the_opening_or_later_events() {
    let (mut link, mut ctl) = elite_opening();
    ctl.apply(Request::SetPower(true)).unwrap();
    link.report_locked_touch();
    link.on_bytes(12, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 13), b"event_occured 9 4\r");
    link.on_bytes(14, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 15), b"event_occured 9 2\r");
    link.on_bytes(16, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 17), b"properties_changed 2 1 true\r");
}

#[test]
fn an_opening_behind_a_pending_reply_cannot_wait_for_another_switch_off() {
    let (mut link, mut ctl) = online(&MEB1);
    assert_eq!(pull(&mut link, &ctl, POLL_MS), b"get_down\r");
    let open = Snapshot {
        door_open: true,
        ..Snapshot::default()
    };
    assert!(with_snapshot(&mut link, &ctl, POLL_MS + 1, open).is_empty());
    ctl.apply(Request::SetPower(false)).unwrap();
    assert!(pull(&mut link, &ctl, POLL_MS + 2).is_empty());
    ctl.apply(Request::SetPower(true)).unwrap();
    link.on_bytes(POLL_MS + 3, b"down none\r", &mut ctl);
    assert!(pull(&mut link, &ctl, POLL_MS + 3).is_empty());
    assert_eq!(pull(&mut link, &ctl, POLL_MS + 4), b"event_occured 9 4\r");
    link.on_bytes(POLL_MS + 5, b"ok\r", &mut ctl);
    assert_eq!(link.next_deadline_ms(), 2 * POLL_MS);
}

#[test]
fn a_poll_spanning_the_cloud_lease_can_still_deliver_a_command() {
    for profile in [&MEB1, &ZA1] {
        let (mut link, mut ctl) = online(profile);
        let expiry = 1 + PEER_LOST_MS;
        assert_eq!(pull(&mut link, &ctl, expiry - 1), b"get_down\r");
        assert!(link.network().is_some());
        assert_eq!(link.next_deadline_ms(), expiry);
        assert!(pull(&mut link, &ctl, expiry).is_empty());
        assert_eq!(link.network(), None);
        link.on_bytes(expiry + 1, b"down get_properties 2 1\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, expiry + 1), b"result 2 1 0 true\r");
        link.on_bytes(expiry + 2, b"ok\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, expiry + 2), b"net\r");
    }
}

#[test]
fn a_returning_factory_radio_must_confirm_cloud_before_receiving_notifications() {
    for profile in [&MEB1, &ZA1] {
        let (mut link, mut ctl) = online(profile);
        assert_eq!(pull(&mut link, &ctl, POLL_MS), b"get_down\r");
        let now = 1 + PEER_LOST_MS;
        link.report_locked_touch();
        assert_eq!(pull(&mut link, &ctl, now), b"get_down\r");
        assert_eq!(link.network(), None);
        link.on_bytes(now, b"down none\r", &mut ctl);
        link.report_locked_touch();
        assert_eq!(pull(&mut link, &ctl, now), b"net\r");
        link.on_bytes(now, b"offline\r", &mut ctl);
        ctl.apply(Request::SetBuzzer(false)).unwrap();
        assert!(pull(&mut link, &ctl, now + 1).is_empty());
        let next = now + POLL_MS;
        assert_eq!(pull(&mut link, &ctl, next), b"get_down\r");
        link.on_bytes(next, b"down MIIO_net_change cloud\r", &mut ctl);
        assert!(pull(&mut link, &ctl, next).starts_with(b"properties_changed 2 1 true "));
    }
}
