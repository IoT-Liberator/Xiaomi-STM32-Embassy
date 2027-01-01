//! Real candidate I²C transfers against the simulated EEPROM, using only
//! synthetic records. The untouched bytes include unknown records and stored power.
use super::{ask, indexed, particle_uart::Stack, power_on, press, reply, run, start, ProductBoard};
use firmware_scenarios::assembly::AfterReset;
use firmware_scenarios::FlashSnapshot;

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

fn read_count(id: &str) -> u64 {
    if indexed(id) {
        14
    } else {
        10
    }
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
    let indexed = indexed(id);
    let mut b = start(id);
    let stack = Stack::mark(&mut b.mcu, super::STACK_BASE, 0x2000_2000);
    let mut expected = fixture(indexed);
    b.ee.borrow_mut().load(&expected);
    run(&mut b, 3000);
    let reads = read_count(id);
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
        if indexed {
            "result 2 1 0 false 2 4 0 1 6 1 0 false 8 1 0 true"
        } else {
            "result 2 1 0 false 2 4 0 1 6 1 0 false 8 1 0 false"
        },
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

// Two real key sequences during the double read. Power is never stored.
// A second short press selects Sleep over a saved Favorite. Untouched
// preferences and the Favorite speed must be restored on a valid read.
// An I²C timeout must also release the motor interlock using live settings.
profile_tests!(boot_race);
fn boot_race(id: &str) {
    for (select_sleep, timeout) in [(true, false), (false, false), (false, true)] {
        let mut b = start(id);
        let mut expected = fixture(indexed(id));
        if select_sleep {
            if indexed(id) {
                expected[11] = 2;
            } else {
                expected[160..163].copy_from_slice(&[2, 66, 32]);
            }
        }
        b.ee.borrow_mut().load(&expected);
        b.set_key(0, true);
        let mode_key = usize::from(id != "mb4");
        for count in 1..=10 {
            wait_for_read(&mut b, count);
            assert!(
                b.host.first("get_down").is_none(),
                "{id}: host solicited a command before settings read {count}"
            );
            assert_eq!(
                b.fan.borrow().run_episodes,
                0,
                "{id}: motor started before applying verified settings (read {count})"
            );
            // Defer one foreground I²C visit per read, inside its 10 ms
            // deadline. The foreground visits between pauses sample the keys.
            let time_out_read = timeout && count == 7;
            defer_foreground(&mut b, if time_out_read { 12 } else { 8 });
            if time_out_read {
                break;
            }
            if count == 5 {
                b.set_key(0, false);
                if select_sleep {
                    // Give the foreground time to sample the power release.
                    // Start the next press before the sixth read's pause, so
                    // the sampled interval spans the 30 ms debounce window.
                    let at = b.mcu.ns() + 300_000;
                    assert_eq!(b.run_until_ns(at), super::Stop::Reached);
                    b.set_key(mode_key, true);
                }
            }
        }
        b.set_key(mode_key, false);
        if !timeout && !indexed(id) {
            let deadline = b.now_ms() + 3000;
            while b.host.first("get_down").is_none() {
                assert!(b.now_ms() < deadline, "{id}: host did not poll");
                run(&mut b, 1);
            }
            assert!(
                b.ee.borrow().reads >= read_count(id),
                "{id}: first host poll preceded the full settings read"
            );
        }
        run(&mut b, 3000);
        let actual = reply(&mut b, "get_properties 2 1 2 4 6 1 8 1");
        if timeout {
            assert_eq!(actual, "result 2 1 0 true 2 4 0 0 6 1 0 true 8 1 0 false");
            assert_eq!(
                b.fan.borrow().run_episodes,
                1,
                "{id}: motor stayed inhibited"
            );
            assert_eq!(b.ee.borrow().reads, 7);
            assert_eq!(b.ee.borrow().write_cycles, 0);
            continue;
        }
        assert_eq!(
            actual,
            if indexed(id) {
                "result 2 1 0 true 2 4 0 1 6 1 0 false 8 1 0 true"
            } else {
                "result 2 1 0 true 2 4 0 1 6 1 0 false 8 1 0 false"
            },
            "live setting overwritten on boot or untouched preferences lost (mode key: {select_sleep})"
        );
        if indexed(id) {
            ask(
                &mut b,
                "get_properties 9 11 13 2 14 1",
                "result 9 11 0 7 13 2 0 1 14 1 0 2",
            );
        } else {
            ask(
                &mut b,
                "get_properties 9 3 7 2",
                "result 9 3 0 1641 7 2 0 6",
            );
        }
        assert_eq!(b.fan.borrow().run_episodes, 1);
        assert_eq!(
            b.ee.borrow().reads,
            read_count(id) + u64::from(select_sleep)
        );
        assert_eq!(b.ee.borrow().write_cycles, u64::from(select_sleep));
        let saved = b.ee.borrow().image();
        assert_eq!(saved, fixture(indexed(id)), "changed unrelated bytes");
        let expected_write = if !select_sleep {
            vec![]
        } else if indexed(id) {
            vec![(11, vec![1])]
        } else {
            vec![(160, vec![1, 33, 16])]
        };
        assert_eq!(b.ee.borrow().write_log, expected_write);

        if select_sleep {
            // Reboot with the exact bytes produced by the winning key.
            // Keep the volatile power state off, but restore all preferences.
            let mut reboot = check_restore(id, &saved, |_| {});
            assert_eq!(
                reply(&mut reboot, "get_properties 2 1 2 4 6 1 8 1"),
                actual.replacen("2 1 0 true", "2 1 0 false", 1)
            );
            if indexed(id) {
                ask(
                    &mut reboot,
                    "get_properties 9 11 13 2 14 1",
                    "result 9 11 0 7 13 2 0 1 14 1 0 2",
                );
            } else {
                ask(
                    &mut reboot,
                    "get_properties 9 3 7 2",
                    "result 9 3 0 1641 7 2 0 6",
                );
            }
            assert_eq!(reboot.ee.borrow().image(), saved);
            assert!(reboot.ee.borrow().write_log.is_empty());
        }
    }
}

// Observe the start of the requested EEPROM transaction at a point where
// the foreground can be paused without leaving an IRQ or Thumb IT block.
fn wait_for_read(b: &mut ProductBoard, count: u64) {
    let deadline = b.mcu.ns() + 10_000_000;
    while b.ee.borrow().reads < count || b.mcu.cpu.it_n != 0 || b.mcu.cpu.ipsr != 0 {
        let at = b.mcu.ns() + 5_000;
        assert!(at < deadline, "no EEPROM read {count}");
        assert_eq!(b.run_until_ns(at), super::Stop::Reached);
    }
    assert_eq!(b.ee.borrow().reads, count);
}

fn defer_foreground(b: &mut ProductBoard, duration_ms: u64) {
    let saved = b.mcu.cpu.regs;
    b.mcu.cpu.regs.r[15] = 0x0800_0101;
    run(b, duration_ms);
    b.mcu.cpu.regs = saved;
}

profile_tests!(host_preference_during_restore, rmb1);
fn host_preference_during_restore(id: &str) {
    let mut b = start(id);
    // Let the synthetic host observe the command result promptly while
    // retaining normal UART delivery to the real MCU parser.
    b.opts.host_step_ms = 1;
    let mut expected = fixture(true);
    b.ee.borrow_mut().load(&expected);
    b.host.queue.push_back("down set_properties 14 1 1".into());
    let mut accepted_early = false;
    for count in 1..read_count(id) {
        wait_for_read(&mut b, count);
        assert!(b.ee.borrow().write_log.is_empty());
        if let Some(answer) = firmware_scenarios::command_reply(&b.host.lines) {
            assert_eq!(answer, "result 14 1 0");
            accepted_early = true;
            break;
        }
        defer_foreground(&mut b, 8);
    }
    assert!(
        accepted_early,
        "4 Lite SET missed the read phase: {:?}",
        b.host.lines
    );

    expected[24] = 1;
    run(&mut b, 3000);
    let restored = |unit: &mut ProductBoard| {
        ask(
            unit,
            "get_properties 2 1 2 4 6 1 8 1 9 11 13 2 14 1",
            "result 2 1 0 false 2 4 0 1 6 1 0 false 8 1 0 true 9 11 0 7 13 2 0 1 14 1 0 1",
        );
        assert_eq!(unit.fan.borrow().run_episodes, 0);
        assert_eq!(unit.ee.borrow().image(), expected);
    };
    restored(&mut b);
    assert_eq!(b.ee.borrow().reads, read_count(id) + 1);
    assert_eq!(b.ee.borrow().write_log, vec![(24, vec![1])]);
    check_restore(id, &expected, restored);
}

fn with_image(id: &str, image: &[u8]) -> ProductBoard {
    check_restore(id, image, |_| {})
}

// A wrongly restored value may also trigger a corrective EEPROM write.
// Check the restored state first so that the original error is visible.
fn check_restore(id: &str, image: &[u8], check: impl FnOnce(&mut ProductBoard)) -> ProductBoard {
    let mut b = start(id);
    b.ee.borrow_mut().load(image);
    run(&mut b, 3000);
    assert_eq!(b.fan.borrow().run_episodes, 0);
    check(&mut b);
    assert_eq!(b.ee.borrow().write_cycles, 0);
    b
}

// Counter bytes from an independent CRC-16/XMODEM calculation for the
// direct protocol, or a plain four-byte count for the indexed one.
fn used_filter(id: &str) -> Vec<u8> {
    let mut data = fixture(indexed(id));
    if indexed(id) {
        data[13..17].copy_from_slice(&3600u32.to_le_bytes());
    } else {
        data[224..230].copy_from_slice(&[16, 14, 0, 0, 166, 0]);
    }
    data
}

const FILTER: &str = "get_properties 4 1 4 3 4 4";
fn used_report(id: &str) -> &'static str {
    if indexed(id) {
        "result 4 1 0 99 4 3 0 0 4 4 0 291"
    } else {
        "result 4 1 0 98 4 3 0 60 4 4 -4005"
    }
}

profile_tests!(filter_restore);
fn filter_restore(id: &str) {
    let data = used_filter(id);
    let b = check_restore(id, &data, |b| {
        assert_eq!(reply(b, FILTER), used_report(id), "incorrect filter units");
    });
    assert_eq!(b.ee.borrow().reads, read_count(id));
    assert_eq!(b.ee.borrow().image(), data);
}

profile_tests!(filter_survives_rejected_update);
fn filter_survives_rejected_update(id: &str) {
    let mut image = fixture(indexed(id));
    let expected = if indexed(id) {
        // 4 Lite: 65 days in a little-endian seconds counter.
        image[13..17].copy_from_slice(&5_616_000_u32.to_le_bytes());
        "result 4 1 0 77 4 3 0 65 4 4 0 226"
    } else {
        // 3C: 48,300 minutes plus independently calculated XMODEM CRC.
        image[224..230].copy_from_slice(&[0xac, 0xbc, 0, 0, 0xda, 0x2e]);
        "result 4 1 0 77 4 3 0 805 4 4 -4005"
    };
    let mut b = with_image(id, &image);
    ask(&mut b, FILTER, expected);

    // These profiles refuse MCU updates. Exercise the request and a later
    // pin reset with the same EEPROM still connected.
    let flash = FlashSnapshot::capture(&b.mcu);
    ask(&mut b, "update_fw force", r#"error "command error" -5001"#);
    ask(&mut b, FILTER, expected);
    flash.check(&b.mcu, &[]);
    assert_eq!(b.ee.borrow().write_cycles, 0);
    assert_eq!(b.ee.borrow().image(), image);

    let reads = b.ee.borrow().reads;
    b.opts.after_reset = AfterReset::Boot;
    b.pin_reset();
    assert_eq!(b.reset_log.pop().unwrap().1, "NRST");
    run(&mut b, 3600);
    assert_eq!(b.ee.borrow().reads, reads + read_count(id));
    ask(&mut b, FILTER, expected);
    assert_eq!(b.ee.borrow().write_cycles, 0);
    assert_eq!(b.ee.borrow().image(), image);
}

// The fitted part is unidentified. Exercise competing page geometries with
// the same record and a nonzero byte at the page wrap destination.
profile_tests!(filter_write_respects_unconfirmed_pages, rmb1);
fn filter_write_respects_unconfirmed_pages(id: &str) {
    for page in [32, 16, 8] {
        let mut data = used_filter(id);
        let mut b = with_image(id, &data);
        b.ee.borrow_mut().page = page;
        ask(&mut b, FILTER, used_report(id));
        ask(&mut b, "action 4 1", "result 4 1 0");
        run(&mut b, 100);
        data[13..17].fill(0);
        let saved = b.ee.borrow().image();
        if let Some(i) = saved.iter().zip(&data).position(|(a, b)| a != b) {
            panic!(
                "page {page} changed data at byte {i}, expected {}, found {}",
                data[i], saved[i]
            );
        }
        let mut reboot = with_image(id, &saved);
        ask(&mut reboot, FILTER, "result 4 1 0 100 4 3 0 0 4 4 0 291");
    }
}

// The seconds counter spans a page boundary. Run long enough to cross
// both 2^24 seconds and a whole minute, then stop to request a checkpoint.
profile_tests!(filter_carry, rmb1);
fn filter_carry(id: &str) {
    let mut image = fixture(true);
    image[13..17].copy_from_slice(&0x00ff_ffff_u32.to_le_bytes());
    let mut b = with_image(id, &image);
    b.ee.borrow_mut().page = 16;
    let report = "result 4 1 0 33 4 3 0 194 4 4 0 97";
    ask(&mut b, FILTER, report);
    power_on(&mut b);
    // At 74 µg/m³, 32 running seconds add 48 weighted seconds.
    run(&mut b, 32_000);
    assert!(b.ee.borrow().write_log.is_empty());
    b.host
        .queue
        .push_back("down set_properties 2 1 false".into());
    let mut snapshots = Vec::new();
    for _ in 0..800 {
        run(&mut b, 1);
        let memory = b.ee.borrow();
        if memory.write_log.len() > snapshots.len() {
            snapshots.push(memory.image());
        }
    }
    assert_eq!(snapshots.len(), 3);
    for (interrupted, low) in snapshots.iter().zip([[255; 3], [47, 0, 0]]) {
        let mut partial = image.clone();
        partial[13..16].copy_from_slice(&low);
        partial[16] = 0xfe;
        assert_eq!(*interrupted, partial);
        let mut reboot = with_image(id, interrupted);
        ask(&mut reboot, FILTER, "result 4 1 0 0 4 3 0 1000 4 4 0 0");
        ask(&mut reboot, "get_properties 91 1", "result 91 1 0 1");
        ask(&mut reboot, "get_properties 91 3", "result 91 3 0 32");
        assert_eq!(reboot.ee.borrow().image(), *interrupted);
        assert!(reboot.ee.borrow().write_log.is_empty());
        ask(&mut reboot, "action 4 1", "result 4 1 0");
        run(&mut reboot, 100);
        ask(&mut reboot, FILTER, "result 4 1 0 100 4 3 0 0 4 4 0 291");
        ask(&mut reboot, "get_properties 91 3", "result 91 3 0 0");
        partial[13..17].fill(0);
        assert_eq!(reboot.ee.borrow().image(), partial);
    }
    let saved = b.ee.borrow().image();
    let used = u32::from_le_bytes(saved[13..17].try_into().unwrap());
    assert_eq!(used, 0x00ff_ffff + 48);
    assert_eq!(b.ee.borrow().reads, read_count(id) + 3);
    assert_eq!(
        b.ee.borrow().write_log,
        [(16, vec![0xfe]), (13, vec![47, 0, 0]), (16, vec![1])]
    );
    image[13..17].copy_from_slice(&used.to_le_bytes());
    assert_eq!(saved, image);
    let mut reboot = with_image(id, &saved);
    ask(&mut reboot, FILTER, report);
}

profile_tests!(filter_second_page_refused, rmb1);
fn filter_second_page_refused(id: &str) {
    let mut image = used_filter(id);
    image[16] = 1;
    let mut b = with_image(id, &image);
    ask(&mut b, "get_properties 91 1", "result 91 1 0 1");
    ask(&mut b, "get_properties 91 3", "result 91 3 0 0");
    // Make the first page stay busy when the second write starts.
    b.ee.borrow_mut().t_wr_us = 20_000;
    ask(&mut b, "action 4 1", "result 4 1 0");
    run(&mut b, 800);
    ask(&mut b, "get_properties 91 3", "result 91 3 0 32");
    ask(&mut b, "set_properties 6 1 true", "result 6 1 0");
    run(&mut b, 100);
    assert_eq!(b.ee.borrow().busy_nacks, 1);
    assert_eq!(b.ee.borrow().write_log, [(13, vec![0; 3])]);
    image[13..16].fill(0);
    let interrupted = b.ee.borrow().image();
    assert_eq!(interrupted, image);
    // The failed explicit reset left the original high byte intact.
    // Reboot with those bytes, without replaying the reset.
    let mut reboot = with_image(id, &interrupted);
    ask(&mut reboot, FILTER, "result 4 1 0 33 4 3 0 194 4 4 0 97");
    assert!(reboot.ee.borrow().write_log.is_empty());
}

profile_tests!(filter_reset);
fn filter_reset(id: &str) {
    let mut data = used_filter(id);
    let mut b = with_image(id, &data);
    ask(&mut b, FILTER, used_report(id));
    let expected = if indexed(id) {
        ask(&mut b, "action 4 1", "result 4 1 0");
        run(&mut b, 100);
        assert_eq!(
            b.ee.borrow().reads,
            read_count(id) + 1,
            "unverified filter reset"
        );
        // Exact program boundaries. The same four bytes are read back together.
        assert_eq!(b.ee.borrow().write_log, [(13, vec![0; 3]), (16, vec![0])]);
        data[13..17].fill(0);
        "result 4 1 0 100 4 3 0 0 4 4 0 291"
    } else {
        ask(&mut b, "action 4 1", "result -4006");
        run(&mut b, 100);
        assert_eq!(b.ee.borrow().write_cycles, 0);
        used_report(id)
    };
    ask(&mut b, FILTER, expected);
    let saved = b.ee.borrow().image();
    assert_eq!(saved, data);
    let mut reboot = with_image(id, &saved);
    ask(&mut reboot, FILTER, expected);
}

profile_tests!(filter_read_disagreement);
fn filter_read_disagreement(id: &str) {
    let data = used_filter(id);
    let mut b = start(id);
    {
        let mut e = b.ee.borrow_mut();
        e.load(&data);
        e.glitch_on_read = 2;
    }
    run(&mut b, 3000);
    assert_eq!(b.ee.borrow().glitch_on_read, 0);
    ask(
        &mut b,
        FILTER,
        if indexed(id) {
            "result 4 1 0 0 4 3 0 1000 4 4 0 0"
        } else {
            "result 4 1 0 100 4 3 0 0 4 4 -4005"
        },
    );
    ask(
        &mut b,
        "get_properties 2 4 6 1",
        "result 2 4 0 1 6 1 0 false",
    );
    assert_eq!(b.ee.borrow().data_writes, 0);
    assert_eq!(b.ee.borrow().image(), data);
}

profile_tests!(invalid_preferences);
fn invalid_preferences(id: &str) {
    let mut data = used_filter(id);
    if indexed(id) {
        data[24] = 3;
    } else {
        data[259] ^= 1;
    }
    let mut b = with_image(id, &data);
    ask(
        &mut b,
        "get_properties 2 4 6 1 8 1",
        "result 2 4 0 0 6 1 0 true 8 1 0 false",
    );
    ask(&mut b, FILTER, used_report(id));
    ask(
        &mut b,
        "set_properties 6 1 false 2 4 2",
        "result 6 1 0 2 4 0",
    );
    run(&mut b, 100);
    ask(
        &mut b,
        "get_properties 2 4 6 1",
        "result 2 4 0 2 6 1 0 false",
    );
    assert_eq!(b.ee.borrow().data_writes, 0);
    assert_eq!(b.ee.borrow().image(), data);
}

profile_tests!(lock_storage);
fn lock_storage(id: &str) {
    let mut data = used_filter(id);
    if indexed(id) {
        data[21] = 0;
    }
    let mut b = with_image(id, &data);
    ask(&mut b, "get_properties 8 1", "result 8 1 0 false");
    ask(&mut b, "set_properties 8 1 true", "result 8 1 0");
    press(&mut b, 0, 120);
    assert_eq!(b.fan.borrow().run_episodes, 0);
    if indexed(id) {
        data[21] = 1;
    }
    assert_eq!(b.ee.borrow().write_cycles, u64::from(indexed(id)));
    let saved = b.ee.borrow().image();
    assert_eq!(saved, data, "lock changed an unrelated field");
    let mut reboot = check_restore(id, &saved, |reboot| {
        assert_eq!(
            reply(reboot, "get_properties 8 1"),
            if indexed(id) {
                "result 8 1 0 true"
            } else {
                "result 8 1 0 false"
            },
            "incorrect lock restoration"
        );
    });
    press(&mut reboot, 0, 120);
    assert_eq!(reboot.fan.borrow().run_episodes, u64::from(!indexed(id)));
}

profile_tests!(undocumented_bytes);
fn undocumented_bytes(id: &str) {
    let mut expected = used_filter(id);
    let mut b = with_image(id, &expected);
    let cmd = if indexed(id) {
        expected[11] = 2;
        expected[12] = 1;
        expected[17] = 2;
        expected[24] = 1;
        "set_properties 2 4 2 6 1 true 13 2 2 14 1 1"
    } else {
        expected[32..35].copy_from_slice(&[1, 33, 16]);
        expected[96..99].fill(0);
        expected[160..163].copy_from_slice(&[2, 66, 32]);
        "set_properties 2 4 2 6 1 true 7 2 0"
    };
    let ack = if indexed(id) {
        "result 2 4 0 6 1 0 13 2 0 14 1 0"
    } else {
        "result 2 4 0 6 1 0 7 2 0"
    };
    ask(&mut b, cmd, ack);
    run(&mut b, 180);
    let writes = if indexed(id) { 4 } else { 3 };
    assert_eq!(b.ee.borrow().write_cycles, writes);
    assert_eq!(b.ee.borrow().reads, read_count(id) + writes);
    assert_eq!(b.ee.borrow().image(), expected);
    ask(&mut b, cmd, ack);
    run(&mut b, 180);
    assert_eq!(
        b.ee.borrow().write_cycles,
        writes,
        "duplicate write after batch"
    );
}

profile_tests!(power_is_volatile);
fn power_is_volatile(id: &str) {
    let data = used_filter(id);
    let mut b = with_image(id, &data);
    power_on(&mut b);
    run(&mut b, 1200);
    ask(&mut b, "set_properties 2 1 false", "result 2 1 0");
    run(&mut b, 120);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert_eq!(b.ee.borrow().write_cycles, 0);
    assert_eq!(b.ee.borrow().image(), data);
}

profile_tests!(minute_rounding, mb4, mb4a);
fn minute_rounding(id: &str) {
    // At 17 h 30 min used, life rounds up to 100%. The next minute
    // changes the percentage without changing the displayed hour count.
    let mut image = fixture(false);
    for (record, percent) in [
        ([26, 4, 0, 0, 204, 175], 100),
        ([27, 4, 0, 0, 120, 217], 99),
    ] {
        image[224..230].copy_from_slice(&record);
        let mut b = with_image(id, &image);
        ask(
            &mut b,
            FILTER,
            &format!("result 4 1 0 {percent} 4 3 0 17 4 4 -4005"),
        );
    }
}

profile_tests!(day_boundary, rmb1);
fn day_boundary(id: &str) {
    let mut image = fixture(true);
    for (seconds, days, remaining) in [(86399_u32, 0, 291), (86400, 1, 290)] {
        image[13..17].copy_from_slice(&seconds.to_le_bytes());
        let mut b = with_image(id, &image);
        ask(
            &mut b,
            FILTER,
            &format!("result 4 1 0 99 4 3 0 {days} 4 4 0 {remaining}"),
        );
    }
}

profile_tests!(readback_fault);
fn readback_fault(id: &str) {
    let mut b = with_image(id, &used_filter(id));
    ask(&mut b, "get_properties 91 1", "result 91 1 0 1");
    ask(&mut b, "get_properties 91 3", "result 91 3 0 0");
    let start = b.host.lines.len();
    b.ee.borrow_mut().glitch_on_read = 1;
    ask(&mut b, "set_properties 6 1 true", "result 6 1 0");
    run(&mut b, 800);
    assert_eq!(
        reply(&mut b, "get_properties 91 3"),
        "result 91 3 0 32",
        "unconfirmed write missed NVM fault"
    );
    let notices = b.host.lines[start..]
        .iter()
        .filter(|(_, l)| l.starts_with("properties_changed") && l.contains(" 91 3 32"))
        .count();
    assert_eq!(notices, 1, "NVM fault notification");
    ask(&mut b, "set_properties 6 1 false", "result 6 1 0");
    run(&mut b, 100);
    assert_eq!(b.ee.borrow().write_cycles, 1);
}
