//! Numeric downlinks enter through the real UART and DMA path. Check both
//! protocol responses and the effects outside the radio link.
use super::{
    ask, boot, indexed, particle_uart::Stack, power_on, press, reference, run, start, Reference,
    STACK_BASE,
};
const ERROR: &str = r#"error "command error" -5001"#;

profile_tests!(announcement);
fn announcement(id: &str) {
    // The factory identity in this exchange has a different purpose from
    // the running image version returned in Service 91.
    let Reference {
        version,
        ble,
        announcement_ms,
        ..
    } = reference(id);
    let b = boot(id);
    let at = b
        .host
        .lines
        .iter()
        .position(|(_, line)| line.starts_with("model "))
        .unwrap();
    let preamble = &b.host.lines[..at];
    if indexed(id) {
        assert_eq!(preamble.len(), 5);
        assert!(preamble.iter().all(|(_, line)| line == "get_down"));
        // The simulated radio pumps completed lines every 20 ms.
        // A poll starting at 560 ms ends after that tick.
        let step = b.opts.host_step_ms;
        for ((at, _), start) in preamble.iter().zip([50u64, 560, 1070, 1580, 2090]) {
            assert_eq!(*at, (start / step + 1) * step, "early command poll");
        }
    } else {
        assert!(preamble.is_empty());
    }
    let frame = &b.host.lines[at..at + 3];
    assert!(
        (announcement_ms..=announcement_ms + 10).contains(&frame[0].0),
        "{frame:?}"
    );
    assert_eq!(
        frame[0].1,
        format!("model {}", firmware_scenarios::segmented_model(id).unwrap())
    );
    assert_eq!(frame[1].1, format!("mcu_version {version}"));
    assert_eq!(frame[2].1, format!("ble_config set {ble}"));
    assert!(!b
        .host
        .lines
        .iter()
        .any(|(_, line)| line.starts_with("set_mcu_auto_ota")));
}

profile_tests!(identity_replay);
fn identity_replay(id: &str) {
    let mut b = start(id);
    b.host.mac = Some("020000000001".into());
    b.host.country = Some("EU".into());
    run(&mut b, 3000);
    let prior = b.host.lines.len();
    let original: Vec<_> = b
        .host
        .lines
        .iter()
        .filter(|(_, l)| l.starts_with("model ") || l.starts_with("mcu_version "))
        .map(|(_, l)| l.clone())
        .collect();
    b.host.queue.push_back("down MIIO_model_req".into());
    b.host.queue.push_back("down MIIO_mcu_version_req".into());
    run(&mut b, 1100);
    let again: Vec<_> = b.host.lines[prior..]
        .iter()
        .filter(|(_, line)| !matches!(line.as_str(), "get_down" | "net"))
        .map(|(_, l)| l.clone())
        .collect();
    assert_eq!(again, original);
    assert_eq!(b.fan.borrow().run_episodes, 0);
}

profile_tests!(region, rmb1);
fn region(id: &str) {
    let mut b = start(id);
    b.host.country = Some("EU".into());
    run(&mut b, 3000);
    ask(&mut b, "get_properties 9 10", "result 9 10 0 2");
    ask(&mut b, "set_properties 9 10 44", "result 9 10 0");
    ask(&mut b, "set_properties 9 10 49", "result 9 10 -4005");
    ask(&mut b, "get_properties 9 10", "result 9 10 0 2");
}

profile_tests!(malformed);
fn malformed(id: &str) {
    let mut b = boot(id);
    for cmd in [
        "set_properties 2 1 true 2 4",
        "set_properties 2 1 true 65536 2 1",
        "unknown 2 1 true",
    ] {
        ask(&mut b, cmd, ERROR);
    }
    ask(
        &mut b,
        "get_properties 2 1 2 4",
        "result 2 1 0 false 2 4 0 0",
    );
    assert_eq!(b.fan.borrow().run_episodes, 0);
    power_on(&mut b);
}

profile_tests!(staged_batch);
fn staged_batch(id: &str) {
    let mut b = boot(id);
    let cmd = "set_properties 2 1 true 2 4 5 6 1 false 2 1 false";
    let status = if indexed(id) { -4005 } else { -4003 };
    ask(
        &mut b,
        cmd,
        &format!("result 2 1 0 2 4 {status} 6 1 0 2 1 0"),
    );
    ask(
        &mut b,
        "get_properties 2 1 2 4 6 1",
        "result 2 1 0 false 2 4 0 0 6 1 0 false",
    );
    assert_eq!(b.fan.borrow().run_episodes, 0, "partial batch drove motor");
    assert!(!b
        .host
        .lines
        .iter()
        .any(|(_, line)| line.starts_with("properties_changed 2 1 true")));
}

profile_tests!(full_batch);
fn full_batch(id: &str) {
    let mut b = start(id);
    let stack = Stack::mark(&mut b.mcu, STACK_BASE, 0x2000_2000);
    run(&mut b, 3000);
    let set = format!("set_properties{}", " 2 4 1".repeat(32));
    let get = format!("get_properties{}", " 2 4".repeat(32));
    ask(&mut b, &set, &format!("result{}", " 2 4 0".repeat(32)));
    ask(&mut b, &get, &format!("result{}", " 2 4 0 1".repeat(32)));
    ask(&mut b, &format!("{set} 2 1 true"), ERROR);
    ask(
        &mut b,
        "get_properties 2 1 2 4",
        "result 2 1 0 false 2 4 0 1",
    );
    assert_eq!(b.fan.borrow().run_episodes, 0);
    stack.report(id, &b.mcu);
}

profile_tests!(reply_overflow);
fn reply_overflow(id: &str) {
    let mut b = boot(id);
    // Input fits. Output needs more than 512 bytes, so it must not
    // commit the leading power request or send an incomplete status.
    let cmd = format!("set_properties 2 1 true{}", " 65535 65535 1".repeat(31));
    ask(&mut b, &cmd, ERROR);
    ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
    assert_eq!(b.fan.borrow().run_episodes, 0);
}

profile_tests!(read_only);
fn read_only(id: &str) {
    let mut b = boot(id);
    let flash = firmware_scenarios::FlashSnapshot::capture(&b.mcu);
    let tx = b.pms.borrow().frames_sent;
    ask(
        &mut b,
        r#"set_properties 91 4 1 91 5 1 91 13 1 91 43 "11011ed0""#,
        "result 91 4 -4002 91 5 -4002 91 13 -4002 91 43 -4003",
    );
    ask(
        &mut b,
        "get_properties 91 40 91 41 91 50",
        "result 91 40 -4004 91 41 -4004 91 50 -4004",
    );
    run(&mut b, 1100);
    assert!(b.pms.borrow().frames_sent > tx);
    assert_eq!(b.ee.borrow().data_writes, 0);
    flash.check(&b.mcu, &[]);
}

profile_tests!(numeric_actions);
fn numeric_actions(id: &str) {
    let mut b = boot(id);
    if indexed(id) {
        ask(&mut b, "action 2 1", "result 2 1 0");
        run(&mut b, 100);
        assert!(b.fan.borrow().clock_hz() > 0);
        ask(&mut b, "action 9 1", "result 9 1 0");
        ask(&mut b, "get_properties 2 4", "result 2 4 0 1");
        ask(&mut b, "action 2 1", "result 2 1 0");
        assert_eq!(b.fan.borrow().run_episodes, 1);
        ask(&mut b, "action 2 9", "result");
    } else {
        ask(&mut b, "action 2 1", "result -4006");
        ask(&mut b, "action 9 1", "result -4006");
        assert_eq!(b.fan.borrow().run_episodes, 0);
    }
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
}

profile_tests!(delayed_radio);
fn delayed_radio(id: &str) {
    let mut b = start(id);
    b.host.silent = true;
    run(&mut b, 3200);
    assert!(b.host.sent.is_empty());
    press(&mut b, 0, 120);
    assert!(b.fan.borrow().clock_hz() > 0);
    b.host.silent = false;
    run(&mut b, 2600);
    ask(
        &mut b,
        "get_properties 2 1 3 4",
        "result 2 1 0 true 3 4 0 74",
    );
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(countdown);
fn countdown(id: &str) {
    let mut b = boot(id);
    let (service, tick) = if indexed(id) { (11, 10) } else { (9, 2) };
    ask(
        &mut b,
        &format!("set_properties {service} 4 {}", tick + 1),
        &format!("result {service} 4 0"),
    );
    let get = format!("get_properties {service} 4");
    ask(&mut b, &get, &format!("result {service} 4 0 {}", tick + 1));
    run(&mut b, tick * 1000 - 250);
    ask(&mut b, &get, &format!("result {service} 4 0 1"));
    ask(
        &mut b,
        &format!("set_properties {service} 4 0"),
        &format!("result {service} 4 0"),
    );
    ask(&mut b, &get, &format!("result {service} 4 0 0"));
    assert_eq!(b.fan.borrow().run_episodes, 0);
}

fn cloud(id: &str) -> super::ProductBoard {
    let mut b = start(id);
    b.host.mac = Some("020000000001".into());
    b.host.country = Some("EU".into());
    b.host.network = "cloud".into();
    b
}

profile_tests!(cloud_snapshot);
fn cloud_snapshot(id: &str) {
    // Exercise the product's report warmup and grouping independently
    // of the current sensor value returned by an explicit read.
    let mut b = cloud(id);
    run(&mut b, 12000);
    let reports: Vec<_> = b
        .host
        .lines
        .iter()
        .filter(|(_, l)| l.starts_with("properties_changed"))
        .map(|(_, l)| l.as_str())
        .collect();
    if indexed(id) {
        assert_eq!(
            reports,
            [
                r#"properties_changed 2 1 false 2 4 0 3 4 74 6 1 true 3 7 22 3 1 47 8 1 false 9 11 14 4 1 0 4 3 1000 13 2 2 14 1 1 1 5 """#
            ]
        );
    } else {
        assert_eq!(reports,["properties_changed 2 1 false 2 4 0 9 3 2000 3 4 20 4 1 100 4 3 0 8 1 false 6 1 true 7 1 true 7 2 8";2]);
    }
    ask(&mut b, "get_properties 3 4", "result 3 4 0 74");
    assert_eq!(b.fan.borrow().run_episodes, 0);
}

profile_tests!(offline_contact);
fn offline_contact(id: &str) {
    contact_order(boot(id), false);
}

profile_tests!(cloud_contact);
fn cloud_contact(id: &str) {
    let mut b = cloud(id);
    run(&mut b, 6100);
    contact_order(b, true);
}

fn contact_order(mut b: super::ProductBoard, online: bool) {
    power_on(&mut b);
    run(&mut b, 850);
    let start = b.host.lines.len();
    b.set_guard(true);
    run(&mut b, 20);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    run(&mut b, 1000);
    let notices: Vec<_> = b.host.lines[start..]
        .iter()
        .filter(|(_, l)| l.starts_with("properties_changed 2 1") || l.starts_with("event_occured"))
        .map(|(_, l)| l.as_str())
        .collect();
    let off = "properties_changed 2 1 false";
    let event = "event_occured 9 3";
    match (indexed(b.product.id), online) {
        (true, false) => assert!(notices.is_empty()),
        (true, true) => assert_eq!(notices, [event, off]),
        (false, _) => assert_eq!(notices, [off, event]),
    }
    b.set_guard(false);
    run(&mut b, 400);
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(short_contacts);
fn short_contacts(id: &str) {
    use firmware_scenarios::miio::EventAnswer;

    let off = "properties_changed 2 1 false";
    let event = "event_occured 9 3";
    for online in [false, true] {
        let mut b = if online { cloud(id) } else { start(id) };
        run(&mut b, 6100);
        for offset in [0, 1, 3, 5] {
            let episodes = b.fan.borrow().run_episodes;
            power_on(&mut b);
            run(&mut b, 850 + offset);
            let start = b.host.lines.len();
            b.host.event_answers.insert((9, 3), EventAnswer::None);
            b.set_guard(true);
            run(&mut b, 3);
            b.set_guard(false);
            run(&mut b, 17);
            assert_eq!(
                b.fan.borrow().clock_hz(),
                0,
                "offset {offset}, cloud {online}"
            );
            run(&mut b, 1000);

            let mut notices = b.host.lines[start..]
                .iter()
                .filter_map(|(_, line)| (line == off || line == event).then_some(line.as_str()));
            match (indexed(id), online) {
                (true, false) => assert_eq!(notices.next(), None),
                (true, true) => assert_eq!(notices.next(), Some(event)),
                (false, _) => {
                    assert_eq!(notices.next(), Some(off));
                    assert_eq!(notices.next(), Some(event));
                }
            }

            // Do not assume a retry count for numeric events. Restore normal replies
            // and prove the link can read back the latched OFF with the contact closed.
            b.host.event_answers.remove(&(9, 3));
            run(&mut b, 1200);
            ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
            assert_eq!(b.fan.borrow().run_episodes, episodes + 1);
        }
    }
}

profile_tests!(contact_open_at_startup);
fn contact_open_at_startup(id: &str) {
    for online in [false, true] {
        let mut b = if online { cloud(id) } else { start(id) };
        b.set_guard(true);
        run(&mut b, 6100);
        assert_eq!(b.fan.borrow().clock_hz(), 0);
        assert!(!b
            .host
            .lines
            .iter()
            .any(|(_, line)| line == "event_occured 9 3"));
        b.set_guard(false);
        run(&mut b, 250);
        assert_eq!(b.fan.borrow().run_episodes, 0);
        power_on(&mut b);
        assert_eq!(b.fan.borrow().run_episodes, 1);
    }
}

profile_tests!(contact_during_update_request);
fn contact_during_update_request(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    let before = firmware_scenarios::FlashSnapshot::capture(&b.mcu);
    let start = b.host.lines.len();
    b.host.poll_update = true;
    run(&mut b, 750);
    assert!(b.fan.borrow().clock_hz() > 0);
    b.set_guard(true);
    run(&mut b, 20);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    b.set_guard(false);
    run(&mut b, 1500);
    let after = &b.host.lines[start..];
    assert!(
        after.iter().filter(|(_, l)| l == ERROR).count() >= 2,
        "{after:?}"
    );
    assert_eq!(b.fan.borrow().run_episodes, 1);
    assert_eq!(b.ee.borrow().data_writes, 0);
    before.check(&b.mcu, &[]);
}
