//! Real candidate I²C transfers against the simulated EEPROM, using only
//! synthetic records. The untouched bytes include power, lock and counters.
use super::{ask, particle_uart::Stack, run, start};

#[test]
fn mb4() {
    exercise("mb4");
}

#[test]
fn mb4a() {
    exercise("mb4a");
}

#[test]
fn rmb1() {
    exercise("rmb1");
}

fn fixture(indexed: bool) -> Vec<u8> {
    let mut image = vec![0x93; 8192];
    if indexed {
        for (address, value) in [(11, 1), (12, 0), (17, 1), (18, 7), (21, 1), (24, 2)] {
            image[address] = value;
        }
    } else {
        // CRC-16/XMODEM, initial register zero. Values calculated separately
        // from the firmware. Include a stored power request that must not run.
        image[..3].copy_from_slice(&[1, 33, 16]);
        image[32..35].copy_from_slice(&[0, 0, 0]);
        image[96..99].copy_from_slice(&[6, 198, 96]);
        image[160..163].copy_from_slice(&[1, 33, 16]);
        image[256..260].copy_from_slice(&[105, 6, 116, 209]); // 1641 RPM
    }
    image
}

fn exercise(id: &str) {
    let indexed = id == "rmb1";
    let mut b = start(id);
    let stack = Stack::mark(&mut b.mcu, super::STACK_BASE, 0x2000_2000);
    let mut expected = fixture(indexed);
    b.ee.borrow_mut().load(&expected);
    run(&mut b, 3000);
    let reads = if indexed { 10 } else { 8 };
    assert_eq!(b.ee.borrow().reads, reads);
    assert_eq!(b.ee.borrow().write_cycles, 0);
    assert_eq!(b.fan.borrow().run_episodes, 0);
    assert!(
        !b.host
            .lines
            .iter()
            .any(|(_, line)| line.starts_with("properties_changed")),
        "restored preferences were announced as live changes"
    );
    let common = "get_properties 2 1 2 4 6 1 8 1";
    ask(
        &mut b,
        common,
        "result 2 1 0 false 2 4 0 1 6 1 0 false 8 1 0 false",
    );
    let (get, initial, changed, set, ack) = if indexed {
        expected[18] = 4;
        (
            "get_properties 9 11 13 2 14 1",
            "result 9 11 0 7 13 2 0 1 14 1 0 2",
            "result 9 11 0 4 13 2 0 1 14 1 0 2",
            "set_properties 9 11 4",
            "result 9 11 0",
        )
    } else {
        expected[256..260].copy_from_slice(&[21, 6, 64, 156]); // 1557 RPM
        (
            "get_properties 9 3 7 2",
            "result 9 3 0 1641 7 2 0 6",
            "result 9 3 0 1557 7 2 0 6",
            "set_properties 9 3 1557",
            "result 9 3 0",
        )
    };
    ask(&mut b, get, initial);
    ask(&mut b, set, ack);
    ask(&mut b, set, ack);
    run(&mut b, 100);
    let saved = b.ee.borrow().image();
    assert_eq!(saved, expected);
    assert_eq!(b.ee.borrow().write_cycles, 1, "duplicate programmed twice");
    assert_eq!(b.ee.borrow().reads, reads + 1, "missing read-back");
    assert_eq!(b.ee.borrow().busy_nacks, 0);
    // Inject a programming delay beyond the modeled 5 ms. Opening the
    // contact must stop the fan while the EEPROM is still busy. A NACK
    // on verification must not turn into a second programming attempt.
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    run(&mut b, 100);
    assert!(b.fan.borrow().clock_hz() > 0);
    b.ee.borrow_mut().t_wr_us = 20_000;
    b.host
        .queue
        .push_back("down set_properties 6 1 true".into());
    for _ in 0..2000 {
        run(&mut b, 1);
        if b.ee.borrow().write_cycles == 2 {
            break;
        }
    }
    assert!(b.ee.borrow().busy(b.now_ps()));
    b.set_guard(true);
    run(&mut b, 2);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert!(b.ee.borrow().busy(b.now_ps()));
    run(&mut b, 100);
    assert_eq!(b.ee.borrow().busy_nacks, 1);
    assert_eq!(b.ee.borrow().write_cycles, 2);
    stack.report(id, &b.mcu);

    let mut reboot = start(id);
    reboot.ee.borrow_mut().load(&saved);
    run(&mut reboot, 3000);
    ask(&mut reboot, get, changed);
    assert_eq!(reboot.fan.borrow().run_episodes, 0);
    // A corrupted read-back cannot confirm the write. Continue accepting
    // normal requests but never issue another write on the uncertain image.
    reboot.ee.borrow_mut().glitch_on_read = 1;
    ask(&mut reboot, "set_properties 6 1 true", "result 6 1 0");
    ask(&mut reboot, "set_properties 2 4 2", "result 2 4 0");
    run(&mut reboot, 100);
    ask(&mut reboot, "get_properties 2 4", "result 2 4 0 2");
    assert_eq!(reboot.ee.borrow().reads, reads + 1);
    assert_eq!(reboot.ee.borrow().write_cycles, 1);

    // Keep an inconsistent startup read from becoming a settings restore.
    let mut noisy = start(id);
    noisy.ee.borrow_mut().load(&saved);
    noisy.ee.borrow_mut().glitch_on_read = reads;
    run(&mut noisy, 3000);
    assert_eq!(noisy.ee.borrow().reads, reads);
    ask(
        &mut noisy,
        common,
        "result 2 1 0 false 2 4 0 0 6 1 0 true 8 1 0 false",
    );
    ask(&mut noisy, "set_properties 2 4 2", "result 2 4 0");
    run(&mut noisy, 100);
    assert_eq!(noisy.ee.borrow().write_cycles, 0);
}
