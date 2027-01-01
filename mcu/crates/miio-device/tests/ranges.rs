//! Wire spelling and admission of the service 91 range query.
#![allow(clippy::indexing_slicing)]

mod common;

use miio_device::{Device, DeviceState, PEER_LOST_MS, POLL_MS, code, range};
use range::{Domain, Query};

#[test]
fn parses_exactly_one_property_and_operation() {
    assert_eq!(range::parse("air_get 91 62"), None);
    assert_eq!(range::parse("range_get_other 91 62 3 7 0"), None);
    assert_eq!(
        range::parse("range_get 91 62 3 7 0"),
        Some(Ok(Query {
            siid: 3,
            piid: 7,
            op: 0,
        }))
    );
    assert_eq!(
        range::parse(" range_get  91 62 65535 1 1 "),
        Some(Ok(Query {
            siid: u16::MAX,
            piid: 1,
            op: 1,
        }))
    );
    for malformed in [
        "range_get",
        "range_get 91 61 3 7 0",
        "range_get 90 62 3 7 0",
        "range_get 91 62 0 7 0",
        "range_get 91 62 3 0 0",
        "range_get 91 62 -1 7 0",
        "range_get 91 62 3 +7 0",
        "range_get 91 62 65536 7 0",
        "range_get 91 62 3 7 2",
        "range_get 91 62 3 7 0 1",
        "range_get 91 62 3 7 \"0",
        "range_get 91 62 3 7 0\r",
        "range_get 91 62 3 7 ０",
        "range_get 91 62 3\t7 0",
    ] {
        assert_eq!(
            range::parse(malformed),
            Some(Err(code::BAD_VALUE)),
            "{malformed}"
        );
    }
}

#[test]
fn writes_canonical_signed_domains_and_exact_errors() -> core::fmt::Result {
    let query = Ok(Query {
        siid: 3,
        piid: 7,
        op: 0,
    });
    let mut line = String::new();
    range::write(&mut line, query, |_| {
        Ok(Domain {
            min: -200,
            max: 800,
            step: 1,
            decimals: 1,
        })
    })?;
    assert_eq!(line, r#"result 91 62 0 "1,3,7,0,-200,800,1,1""#);

    line.clear();
    range::write(&mut line, query, |_| {
        Ok(Domain {
            min: i32::MIN,
            max: i32::MAX,
            step: i32::MAX,
            decimals: 6,
        })
    })?;
    assert_eq!(
        line,
        r#"result 91 62 0 "1,3,7,0,-2147483648,2147483647,2147483647,6""#
    );

    for (status, expected) in [(code::FAILED, "-4004"), (code::UNKNOWN, "-4003")] {
        line.clear();
        range::write(&mut line, query, |_| Err(status))?;
        assert_eq!(line, format!("result 91 62 {expected}"));
    }
    line.clear();
    let mut called = false;
    range::write(&mut line, Err(code::BAD_VALUE), |_| {
        called = true;
        Err(code::FAILED)
    })?;
    assert!(!called);
    assert_eq!(line, "result 91 62 -4005");
    Ok(())
}

fn reply(device: &mut Device, now: u64, view: &DeviceState, command: &[u8]) -> Vec<u8> {
    device.push(now, command);
    assert_eq!(device.pending_set_len(), 0);
    let line = common::pull(device, now, view);
    device.push(now, b"ok\r");
    line
}

#[test]
fn range_query_uses_the_negotiated_poll_and_reserves_no_generic_property() {
    let mut view = common::view();
    let mut device = common::device();
    common::ready(&mut device, &view);

    view.service91.capabilities = range::CAPABILITY;
    let query = b"down range_get 91 62 3 8 0\r";
    assert_eq!(reply(&mut device, 3, &view, query), b"result 91 62 -4004\r");
    let mut now = device.next_deadline_ms();
    assert_eq!(common::pull(&mut device, now, &view), b"get_down\r");
    assert_eq!(
        reply(&mut device, now, &view, b"down get_properties 91 1 91 2\r"),
        b"result 91 1 0 1 91 2 0 512\r"
    );

    now = now.saturating_add(POLL_MS);
    view.temp_deci = None;
    assert_eq!(common::pull(&mut device, now, &view), b"get_down\r");
    device.push(now, query);
    view.temp_deci = Some(215);
    assert_eq!(
        common::pull(&mut device, now, &view),
        b"result 91 62 0 \"1,3,8,0,-400,1250,1,1\"\r"
    );
    device.push(now, b"ok\r");

    now = now.saturating_add(POLL_MS);
    assert_eq!(common::pull(&mut device, now, &view), b"get_down\r");
    assert_eq!(
        reply(&mut device, now, &view, b"down range_get 91 62 3 8 1\r"),
        b"result 91 62 -4003\r"
    );

    now = now.saturating_add(POLL_MS);
    assert_eq!(common::pull(&mut device, now, &view), b"get_down\r");
    assert_eq!(
        reply(&mut device, now, &view, b"down range_get 91 62 3 8 \"0\r"),
        b"result 91 62 -4005\r"
    );

    now = now.saturating_add(POLL_MS);
    assert_eq!(common::pull(&mut device, now, &view), b"get_down\r");
    assert_eq!(
        reply(&mut device, now, &view, b"down get_properties 91 62\r"),
        b"result 91 62 -4001\r"
    );

    now = now.saturating_add(POLL_MS);
    assert_eq!(common::pull(&mut device, now, &view), b"get_down\r");
    view.service91.capabilities = 0;
    assert_eq!(
        reply(&mut device, now, &view, query),
        b"result 91 62 -4003\r"
    );

    now = now.saturating_add(PEER_LOST_MS);
    assert_eq!(
        common::pull(&mut device, now, &view),
        b"model zhimi.airpurifier.mb3\r"
    );
    assert!(!device.extended());
}

#[test]
fn the_outer_factory_scheduler_cannot_grant_a_missing_range_capability() {
    let mut device = common::device();
    let mut view = common::view();
    let mut request = |command: &[u8], mask| {
        let mut out = [0; 512];
        view.service91.capabilities = mask;
        device.delegated_peer(0, true);
        assert_eq!(device.delegated_command(command, &mut out), Some(Ok(())));
        let n = device
            .delegated_result(0, &view, &mut out, |_, _| Err(-1), |_| Err(-1))
            .unwrap_or_default();
        out[..n].to_vec()
    };
    let domain = b"down range_get 91 62 91 21 1";
    assert_eq!(request(domain, 512), b"result 91 62 -4004\r");
    assert_eq!(
        request(b"down get_properties 91 1", 0),
        b"result 91 1 0 1\r"
    );
    assert_eq!(request(domain, 0), b"result 91 62 -4003\r");
    assert_eq!(
        request(domain, 512),
        b"result 91 62 0 \"1,91,21,1,0,600,1,0\"\r"
    );
}
