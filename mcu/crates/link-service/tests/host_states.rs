//! What the host says about itself and what the link does about it, through [`link_service::HostLink`]:
//! its network, the progress of its update, the update of the controller, and the door event.

mod common;

use common::{ctl, deliver_down, identify, new_link, pull, ready_to_poll};
use link_service::{LINE_OUT, Snapshot};

#[test]
fn a_uart_error_cannot_join_two_fragments_into_an_update() {
    for model in purifier_profiles::BufferedModel::all() {
        let mut ctl = ctl();
        let mut link = link_service::HostLink::new(Default::default(), 0, model);
        let mut now = 0;
        deliver_down(&mut link, &mut ctl, &mut now, b"down update_");
        link.receive_error();
        link.on_bytes(now + 10, b"fw\r", &mut ctl);
        assert!(!link.update_hold(), "{model:?}");
        assert!(!link.take_update_silence());
        link.on_bytes(now + 11, b"down get_properties 91 1\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, now + 11), b"result 91 1 0 1\r");
    }
}

#[test]
fn a_uart_error_before_any_kept_byte_discards_through_the_next_terminator() {
    let mut ctl = ctl();
    let mut link = new_link();
    ready_to_poll(&mut link, &mut ctl);
    link.receive_error();
    link.on_bytes(13, b"down set_properties 2 2 true\r\n", &mut ctl);
    assert!(!ctl.settings().power);
    link.on_bytes(14, b"down set_properties 2 2 true\r", &mut ctl);
    assert!(ctl.settings().power);
    assert_eq!(pull(&mut link, &ctl, 14), b"result 2 2 0\r");
}

#[test]
fn a_new_poll_cannot_revalidate_the_tail_of_a_damaged_line() {
    let mut ctl = ctl();
    let mut link = new_link();
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(3, b"down set_properties 2 2 ", &mut ctl);
    link.receive_error();
    let next = 2 + miio_device::REPLY_MS;
    assert_eq!(pull(&mut link, &ctl, next), b"get_down\r");
    link.on_bytes(next + 1, b"down set_properties 2 2 true\r", &mut ctl);
    assert!(!ctl.settings().power);
    link.on_bytes(next + 2, b"down set_properties 2 2 true\r", &mut ctl);
    assert!(ctl.settings().power);
}

#[test]
fn each_network_state_from_the_host_is_kept() {
    let mut ctl = ctl();
    let mut link = new_link();
    assert_eq!(link.network(), None);
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down MIIO_net_change uap\r", &mut ctl);
    assert_eq!(link.network(), Some(link_service::NetState::Uap));
    let mut now = 3;
    for (token, want) in [
        (&b"unprov"[..], Some(link_service::NetState::Unprov)),
        (b"offline", Some(link_service::NetState::Offline)),
        (b"local", Some(link_service::NetState::Local)),
        (b"cloud", Some(link_service::NetState::Cloud)),
        (b"updating", Some(link_service::NetState::Updating)),
    ] {
        // Answer reports until the device polls again, then deliver the change.
        loop {
            now += 1_000;
            let asked = pull(&mut link, &ctl, now);
            if asked == b"get_down\r" {
                break;
            }
            if !asked.is_empty() {
                link.on_bytes(now, b"ok\r", &mut ctl);
            }
        }
        let mut line = b"down MIIO_net_change ".to_vec();
        line.extend_from_slice(token);
        line.push(b'\r');
        link.on_bytes(now, &line, &mut ctl);
        assert_eq!(link.network(), want, "{}", String::from_utf8_lossy(token));
    }
    assert!(!link.extended());
}

#[test]
fn the_update_bar_keeps_its_maximum_and_a_step_back_after_the_restart_turns_red() {
    use link_service::NetState::{Offline, Updating};
    const MB3: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb3.expect_buffered();
    const MB5: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb5.expect_buffered();
    const MEB1: purifier_profiles::BufferedModel = purifier_profiles::Model::Meb1.expect_buffered();
    const VB4: purifier_profiles::BufferedModel = purifier_profiles::Model::Vb4.expect_buffered();
    const ZA1: purifier_profiles::BufferedModel = purifier_profiles::Model::Za1.expect_buffered();
    for model in [MB3, MEB1, MB5, VB4, ZA1] {
        let mut ctl = ctl();
        let identity = link_service::Identity {
            fw: common::fw(),
            ..Default::default()
        };
        let mut link = link_service::HostLink::new(identity, 0, model);
        let mut now = 0;
        let mut seen = Vec::new();
        for line in [
            &b"down MIIO_net_change updating 50\r"[..],
            b"down MIIO_net_change updating 51\r",
            b"down MIIO_net_change updating 72\r",
            // The ESP32 restarts and reports its network before the next step.
            b"down MIIO_net_change offline\r",
            b"down MIIO_net_change updating 51\r",
            b"down MIIO_net_change updating 72\r",
            b"down MIIO_net_change updating 80\r",
        ] {
            deliver_down(&mut link, &mut ctl, &mut now, line);
            let p = link.update_progress();
            seen.push((link.network(), p.shown(), p.red()));
            if p.last() == Some(72) && !p.red() && link.network() == Some(Updating) {
                // A restart can leave the UART silent for longer than the peer lease.
                now += miio_device::PEER_LOST_MS;
                let _ = pull(&mut link, &ctl, now);
                assert_eq!(link.network(), Some(Updating), "{model:?}");
                assert_eq!(link.update_progress().shown(), Some(72));
            }
        }
        assert_eq!(
            seen,
            [
                (Some(Updating), Some(50), false),
                (Some(Updating), Some(51), false),
                (Some(Updating), Some(72), false),
                (Some(Offline), Some(72), false),
                (Some(Updating), Some(72), true),
                (Some(Updating), Some(72), true),
                (Some(Updating), Some(80), true),
            ]
        );
        // The confirmation ends the session and releases the LED.
        deliver_down(
            &mut link,
            &mut ctl,
            &mut now,
            b"down MIIO_net_change updating 100\r",
        );
        assert_eq!(
            (link.update_progress().shown(), link.update_progress().red()),
            (Some(100), false)
        );
        assert!(!link.extended(), "progress requires no service 91 probe");
    }
}

#[test]
fn updating_without_a_valid_percentage_shows_an_empty_bar() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    let mut now = 2;
    deliver_down(
        &mut link,
        &mut ctl,
        &mut now,
        b"down MIIO_net_change updating\r",
    );
    assert_eq!(link.network(), Some(link_service::NetState::Updating));
    assert_eq!(link.update_progress().shown(), None);
    assert!(!link.update_progress().red());
    // Out of range or malformed values are refused like an unknown token.
    for bad in [
        &b"down MIIO_net_change updating 101\r"[..],
        b"down MIIO_net_change updating -1\r",
        b"down MIIO_net_change updating 5x\r",
        b"down MIIO_net_change cloud 50\r",
        b"down MIIO_net_change updating 50 1\r",
    ] {
        deliver_down(&mut link, &mut ctl, &mut now, bad);
        assert_eq!(
            link.update_progress().shown(),
            None,
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
    assert_eq!(link.network(), Some(link_service::NetState::Updating));
}

#[test]
fn an_update_request_holds_the_fan_and_hands_over_at_standstill() {
    let mut ctl = ctl();
    let mut link = new_link();
    ready_to_poll(&mut link, &mut ctl);
    assert!(!link.update_hold());
    link.observe_standstill(false);
    link.on_bytes(3, b"down update_fw\r", &mut ctl);
    assert!(link.update_hold());
    assert!(link.take_update_silence());
    assert!(!link.take_update_silence());
    // The application says nothing: the original bootloader answers the sender.
    assert!(pull(&mut link, &ctl, 4).is_empty());
    assert!(!link.handover_due(4));
    link.observe_standstill(true);
    assert!(link.handover_due(500));
}

#[test]
fn an_update_without_a_standstill_hands_over_at_the_time_limit() {
    let mut ctl = ctl();
    let mut link = new_link();
    ready_to_poll(&mut link, &mut ctl);
    link.observe_standstill(false);
    link.on_bytes(3, b"down update_fw\r", &mut ctl);
    let limit = 3 + link_service::MIIO_UPDATE_STOP_MAX_MS;
    assert_eq!(link.next_deadline_ms(), limit);
    assert!(!link.handover_due(limit - 1));
    assert!(link.handover_due(limit));
}

#[test]
fn no_handover_without_an_update_request() {
    let mut ctl = ctl();
    let mut link = new_link();
    ready_to_poll(&mut link, &mut ctl);
    link.observe_standstill(true);
    link.on_bytes(3, b"down none\r", &mut ctl);
    assert!(!link.update_hold());
    assert!(!link.handover_due(100_000));
}

#[test]
fn a_door_opened_while_on_raises_one_event() {
    let mut ctl = ctl();
    ctl.apply(purifier_core::Request::SetPower(true)).unwrap();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    let open = Snapshot {
        door_open: true,
        ..Snapshot::default()
    };
    let mut out = [0u8; LINE_OUT];
    let line = link
        .poll_tx(2, ctl.settings(), open, &mut out)
        .unwrap_or_default()
        .to_vec();
    assert_eq!(line, b"event_occured 9 2\r");
    link.on_bytes(3, b"ok\r", &mut ctl);
    let line = link
        .poll_tx(3, ctl.settings(), open, &mut out)
        .unwrap_or_default()
        .to_vec();
    assert_eq!(line, b"get_down\r");
}
