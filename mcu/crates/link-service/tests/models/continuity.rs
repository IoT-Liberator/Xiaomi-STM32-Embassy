//! Factory radios can miss an acknowledgement or restart while the MCU stays powered.
use super::{Controller, HostLink, MEB1, Product, Snapshot, ZA1, link_of, pull, with_snapshot};
use miio_device::{PEER_LOST_MS, REPLY_MS, REPORT_RETRY_MS};
use purifier_core::Request;

fn pull_after_poll(link: &mut HostLink, ctl: &mut Controller, now: u64) -> Vec<u8> {
    let line = pull(link, ctl, now);
    if line == b"get_down\r" {
        link.on_bytes(now, b"down none\r", ctl);
        pull(link, ctl, now)
    } else {
        line
    }
}

fn online(p: &'static Product) -> (HostLink, Controller, u64) {
    let (mut link, mut ctl) = link_of(p);
    link.on_bytes(1, b"down none\r", &mut ctl);
    if p.model == MEB1.model {
        assert_eq!(pull(&mut link, &ctl, 2), b"mac\r");
        link.on_bytes(3, b"020000000001\r", &mut ctl);
    }
    assert_eq!(pull(&mut link, &ctl, 4), b"country_code\r");
    link.on_bytes(5, b"EU\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 6), b"net\r");
    link.on_bytes(7, b"cloud\r", &mut ctl);
    assert!(pull(&mut link, &ctl, 7).is_empty());
    ctl.apply(Request::SetPower(true)).unwrap();
    assert!(pull(&mut link, &ctl, 8).is_empty());
    let on = 8 + if p.model == MEB1.model { 200 } else { 20 };
    assert_eq!(
        pull_after_poll(&mut link, &mut ctl, on),
        b"properties_changed 2 1 true\r"
    );
    link.on_bytes(on, b"ok\r", &mut ctl);
    assert!(pull(&mut link, &ctl, on + 1).is_empty());
    (link, ctl, on + 1)
}

fn elite_opening() -> (HostLink, Controller, u64) {
    let (mut link, mut ctl, now) = online(&MEB1);
    let open = Snapshot {
        door_open: true,
        ..Snapshot::default()
    };
    assert!(with_snapshot(&mut link, &ctl, now + 1, open).is_empty());
    ctl.apply(Request::SetPower(false)).unwrap();
    assert_eq!(
        with_snapshot(&mut link, &ctl, now + 2, open),
        "properties_changed 2 1 false\r"
    );
    (link, ctl, now + 2)
}

#[test]
fn a_missing_off_ack_does_not_starve_the_event_or_the_command_poll() {
    let (mut link, mut ctl, now) = elite_opening();
    let now = now + REPLY_MS;
    assert_eq!(pull(&mut link, &ctl, now), b"event_occured 9 4\r");
    link.on_bytes(now, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, now), b"get_down\r");
    link.on_bytes(now, b"down get_properties 2 1\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, now), b"result 2 1 0 false\r");
}

#[test]
fn a_refused_factory_power_report_retries_only_that_packet() {
    let (mut link, mut ctl, now) = online(&MEB1);
    ctl.apply(Request::SetPower(false)).unwrap();
    let mut at = now + 1;
    let mut line = pull_after_poll(&mut link, &mut ctl, at);
    if line.is_empty() {
        at += 200;
        line = pull_after_poll(&mut link, &mut ctl, at);
    }
    let off = b"properties_changed 2 1 false\r";
    assert_eq!(line, off);
    link.on_bytes(at, b"error\r", &mut ctl);

    let retry = at + REPORT_RETRY_MS;
    for now in (at + 1..retry).step_by(100) {
        assert!(pull_after_poll(&mut link, &mut ctl, now).is_empty());
    }
    assert_eq!(pull_after_poll(&mut link, &mut ctl, retry), off);
    link.on_bytes(retry, b"ok\r", &mut ctl);
    assert!(pull_after_poll(&mut link, &mut ctl, retry + 1).is_empty());
}

#[test]
fn an_immediate_restart_cannot_hold_the_opening_or_later_events() {
    let (mut link, mut ctl, now) = elite_opening();
    ctl.apply(Request::SetPower(true)).unwrap();
    link.report_locked_touch();
    link.on_bytes(now + 1, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, now + 2), b"event_occured 9 4\r");
    link.on_bytes(now + 3, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, now + 4), b"event_occured 9 2\r");
    link.on_bytes(now + 5, b"ok\r", &mut ctl);
    assert!(pull(&mut link, &ctl, now + 6).is_empty());
    assert_eq!(
        pull_after_poll(&mut link, &mut ctl, now + 206),
        b"properties_changed 2 1 true\r"
    );
}

#[test]
fn an_opening_behind_a_pending_reply_cannot_wait_for_another_switch_off() {
    let (mut link, mut ctl, _) = online(&MEB1);
    let poll_at = link.next_deadline_ms();
    assert_eq!(pull(&mut link, &ctl, poll_at), b"get_down\r");
    let open = Snapshot {
        door_open: true,
        ..Snapshot::default()
    };
    assert!(with_snapshot(&mut link, &ctl, poll_at + 1, open).is_empty());
    ctl.apply(Request::SetPower(false)).unwrap();
    assert!(pull(&mut link, &ctl, poll_at + 2).is_empty());
    ctl.apply(Request::SetPower(true)).unwrap();
    link.on_bytes(poll_at + 3, b"down none\r", &mut ctl);
    assert!(pull(&mut link, &ctl, poll_at + 3).is_empty());
    assert_eq!(pull(&mut link, &ctl, poll_at + 4), b"event_occured 9 4\r");
    link.on_bytes(poll_at + 5, b"ok\r", &mut ctl);
    let next = link.next_deadline_ms();
    assert!(next > poll_at + 5);
    assert_eq!(pull(&mut link, &ctl, next), b"get_down\r");
}

#[test]
fn a_poll_spanning_the_cloud_lease_can_still_deliver_a_command() {
    for profile in [&MEB1, &ZA1] {
        let (mut link, mut ctl, _) = online(profile);
        let answered = link.next_deadline_ms();
        assert_eq!(pull(&mut link, &ctl, answered), b"get_down\r");
        link.on_bytes(answered, b"down none\r", &mut ctl);
        let expiry = answered + PEER_LOST_MS;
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
        let (mut link, mut ctl, _) = online(profile);
        let answered = link.next_deadline_ms();
        assert_eq!(pull(&mut link, &ctl, answered), b"get_down\r");
        link.on_bytes(answered, b"down none\r", &mut ctl);
        let poll_at = link.next_deadline_ms();
        assert_eq!(pull(&mut link, &ctl, poll_at), b"get_down\r");
        let now = answered + PEER_LOST_MS;
        link.report_locked_touch();
        assert_eq!(pull(&mut link, &ctl, now), b"get_down\r");
        assert_eq!(link.network(), None);
        link.on_bytes(now, b"down none\r", &mut ctl);
        link.report_locked_touch();
        assert_eq!(pull(&mut link, &ctl, now), b"net\r");
        link.on_bytes(now, b"offline\r", &mut ctl);
        ctl.apply(Request::SetBuzzer(false)).unwrap();
        assert!(pull(&mut link, &ctl, now + 1).is_empty());
        let next = link.next_deadline_ms();
        assert_eq!(pull(&mut link, &ctl, next), b"get_down\r");
        link.on_bytes(next, b"down MIIO_net_change cloud\r", &mut ctl);
        let fresh = pull(&mut link, &ctl, next);
        if !fresh.is_empty() {
            assert!(fresh.starts_with(b"properties_changed "));
            link.on_bytes(next, b"ok\r", &mut ctl);
        }
        link.report_locked_touch();
        let expected = if profile.model == MEB1.model {
            b"event_occured 9 2\r"
        } else {
            b"event_occured 8 1\r"
        };
        assert_eq!(pull(&mut link, &ctl, next + 1), expected);
    }
}

#[test]
fn one_control_pass_of_poll_jitter_does_not_shift_the_factory_schedule() {
    for profile in [&super::MB5, &super::VB4] {
        let (mut link, mut ctl) = link_of(profile);
        link.on_bytes(1, b"down none\r", &mut ctl);
        let period = profile.wire.factory_poll_ms;
        for (due, delay) in [(period, 1), (2 * period, 3), (3 * period, 5)] {
            assert_eq!(pull(&mut link, &ctl, due + delay), b"get_down\r");
            link.on_bytes(due + delay + 1, b"down none\r", &mut ctl);
        }
        assert_eq!(pull(&mut link, &ctl, 4 * period), b"get_down\r");
        link.on_bytes(4 * period + 1, b"down none\r", &mut ctl);
        // Missing a whole period cannot cause a burst of catch-up polls.
        assert_eq!(pull(&mut link, &ctl, 6 * period), b"get_down\r");
        link.on_bytes(6 * period + 1, b"down none\r", &mut ctl);
        assert_ne!(pull(&mut link, &ctl, 6 * period + 1), b"get_down\r");
    }
}
