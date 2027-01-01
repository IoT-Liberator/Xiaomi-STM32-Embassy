//! Panel feedback expires with its host, even before the report probe.
//! A poll reply renews the peer only when its terminating CR arrives.
mod common;

use common::{ctl, deliver_down, pull};
use link_service::{HostLink, QrRequest};
use miio_device::PEER_LOST_MS;
use purifier_core::Controller;
use purifier_profiles::BufferedModel;

/// Start both kinds of feedback through the normal poll and result exchange.
/// The panel has consumed the requests before the host falls silent.
fn active_panel(model: BufferedModel, probe: bool) -> (HostLink, Controller, u64) {
    let mut link = HostLink::new(Default::default(), 0, model);
    let mut ctl = ctl();
    let mut now = 0;
    if probe {
        deliver_down(&mut link, &mut ctl, &mut now, b"down get_properties 91 1\r");
        assert_eq!(pull(&mut link, &ctl, now), b"result 91 1 0 1\r");
        link.on_bytes(now, b"ok\r", &mut ctl);
    }
    deliver_down(
        &mut link,
        &mut ctl,
        &mut now,
        b"down set_properties 91 20 \"30\" 91 21 30\r",
    );
    assert_eq!(pull(&mut link, &ctl, now), b"result 91 20 0 91 21 0\r");
    link.on_bytes(now, b"ok\r", &mut ctl);
    assert_eq!(link.extended(), probe);
    assert_eq!(link.take_identify(), Some(30));
    assert_eq!(link.take_qr(), Some(QrRequest::Window(30)));
    (link, ctl, now + PEER_LOST_MS)
}

#[test]
fn silence_dismisses_direct_panel_commands_with_or_without_a_probe() {
    let mut failures = Vec::new();
    for model in BufferedModel::all() {
        for probe in [false, true] {
            let (mut link, ctl, deadline) = active_panel(model, probe);
            for now in [deadline - 1, deadline, deadline + 1] {
                let _ = pull(&mut link, &ctl, now);
                let expired = now == deadline;
                let expected = (expired.then_some(0), expired.then_some(QrRequest::Hide));
                let actual = (link.take_identify(), link.take_qr());
                if actual != expected {
                    failures.push((model, probe, now, actual, expected));
                }
                assert_eq!(link.extended(), probe && now < deadline);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "unexpected panel feedback: {failures:?}"
    );
}

/// The command is timely for the outstanding poll even if the previous
/// peer expires between the prefix and CR. Read each panel request once.
fn finish_set(
    model: BufferedModel,
    probe: bool,
    offset_ms: i64,
    property: u16,
    value: &str,
) -> (Option<QrRequest>, Option<u16>) {
    let (mut link, mut ctl, deadline) = active_panel(model, probe);
    let poll = deadline - 100;
    assert_eq!(pull(&mut link, &ctl, poll), b"get_down\r");
    let prefix = format!("down set_properties 91 {property} {value}");
    link.on_bytes(poll, prefix.as_bytes(), &mut ctl);
    assert_eq!((link.take_qr(), link.take_identify()), (None, None));
    let now = deadline.checked_add_signed(offset_ms).unwrap();
    link.on_bytes(now, b"\r", &mut ctl);
    assert_eq!(
        pull(&mut link, &ctl, now),
        format!("result 91 {property} 0\r").as_bytes()
    );
    assert_eq!(link.extended(), probe && now < deadline);
    let feedback = (link.take_qr(), link.take_identify());
    link.on_bytes(now, b"ok\r", &mut ctl);
    assert_eq!((link.take_qr(), link.take_identify()), (None, None));
    feedback
}

#[test]
fn a_command_completed_at_expiry_starts_fresh_panel_feedback() {
    for model in BufferedModel::all() {
        for probe in [false, true] {
            for offset in [-1, 0, 1] {
                let expired = offset >= 0;
                assert_eq!(
                    finish_set(model, probe, offset, 21, "60"),
                    (expired.then_some(QrRequest::Hide), Some(60)),
                    "{model:?} probe={probe} Identify at T{offset:+}"
                );
                assert_eq!(
                    finish_set(model, probe, offset, 20, "\"60\""),
                    (Some(QrRequest::Window(60)), expired.then_some(0)),
                    "{model:?} probe={probe} pairing at T{offset:+}"
                );
            }
        }
    }
}

#[test]
fn only_a_downlink_can_answer_a_poll_and_renew_the_peer() {
    for model in BufferedModel::all() {
        for probe in [false, true] {
            for stray in [b"ok\r".as_slice(), b"\r", b"error\r", b"unrelated\r"] {
                for timely_down in [false, true] {
                    let (mut link, mut ctl, deadline) = active_panel(model, probe);
                    assert_eq!(pull(&mut link, &ctl, deadline - 100), b"get_down\r");
                    link.on_bytes(deadline - 1, stray, &mut ctl);
                    if timely_down {
                        link.on_bytes(deadline - 1, b"down none\r", &mut ctl);
                    }
                    let _ = pull(&mut link, &ctl, deadline);
                    assert_eq!(link.extended(), probe && timely_down);
                    assert_eq!(
                        (link.take_identify(), link.take_qr()),
                        (
                            (!timely_down).then_some(0),
                            (!timely_down).then_some(QrRequest::Hide)
                        ),
                        "{model:?} probe={probe} stray={stray:?} timely_down={timely_down}"
                    );
                }
            }
        }
    }
}
