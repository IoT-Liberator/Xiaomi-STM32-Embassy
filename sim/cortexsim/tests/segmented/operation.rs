//! One continuous duty cycle on a blank EEPROM. Keeping this trajectory
//! intact checks that radio requests, sensor outages and key releases
//! cannot accidentally clear a protection or cause an extra motor start.
use super::{
    ask, indexed, keys, panel, reference, reply, run, settled_hz, sleep_hz, start, Keys,
    ProductBoard,
};

pub(super) fn exercise(id: &str) {
    let mut b = after_startup(id);
    let idle = sleep_hz(id);
    ramp_and_recover(&mut b, idle);
    display_readings(&mut b);
    enter_sleep(&mut b, idle);
    interlocks(&mut b, idle);
}

fn after_startup(id: &str) -> ProductBoard {
    let model = format!("model {}", firmware_scenarios::segmented_model(id).unwrap());
    const STARTUP_MS: u64 = 3600;
    let mut b = start(id);
    run(&mut b, STARTUP_MS);
    assert!(
        b.host.lines.iter().any(|(_, line)| line == &model),
        "pc={:x}, lines={:?}",
        b.mcu.cpu.regs.r[15],
        b.host.lines
    );
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert_eq!(b.fan.borrow().run_episodes, 0);
    assert_eq!(b.host.lines[0].1 == "get_down", indexed(id));
    assert_eq!(
        b.host.lines.iter().any(|(_, line)| line == "mac"),
        !indexed(id)
    );
    assert_eq!(
        b.host.lines.iter().any(|(_, line)| line == "country_code"),
        reference(id).country_query
    );
    assert!(!b
        .host
        .lines
        .iter()
        .any(|(_, line)| line.starts_with("set_mcu_auto_ota")));
    reject_updates(&mut b, 0);
    ask(
        &mut b,
        "get_properties 4 1 4 3 4 4 9 1",
        if indexed(id) {
            "result 4 1 0 0 4 3 0 1000 4 4 0 0 9 1 0 0"
        } else {
            "result 4 1 0 100 4 3 0 0 4 4 -4005 9 1 0 0"
        },
    );

    b
}

fn ramp_and_recover(b: &mut ProductBoard, idle_hz: u32) {
    let id = b.product.id;
    ask(b, "set_properties 2 1 true", "result 2 1 0");
    run(b, 2000);
    ask(b, "get_properties 3 4", "result 3 4 0 74");

    assert!(
        b.fan.borrow().clock_hz() > idle_hz,
        "Auto waited for the minute mean"
    );
    run(b, 20_000);
    let active_hz = b.fan.borrow().clock_hz();
    // At 74 the common curve is 19/45 of the way from the 55 to the
    // 100 µg/m³ anchor. The clock readout is in whole Hz.
    assert_eq!(
        active_hz,
        settled_hz(b.product.id),
        "{id} settled Auto clock"
    );
    assert_eq!(
        b.fan.borrow().run_episodes,
        1,
        "{id} restarted during the ramp"
    );
    reject_updates(b, active_hz);
    particle_loss_and_recovery(b, idle_hz, active_hz);
}

fn display_readings(b: &mut ProductBoard) {
    let firmware_scenarios::assembly::Display::Digits(panel) = &b.display else {
        panic!("expected a segment display")
    };
    assert!(panel.borrow().on);
    assert_eq!(panel::pm_digits(b), [0x3f, 7, 0x66], "074 on the display");
    if b.sht4x.is_some() {
        assert!(b.sht4x.as_ref().unwrap().borrow().frames_read >= 2);
        ask(b, "get_properties 3 1 3 7", "result 3 1 0 47 3 7 0 22");
        ask(b, "set_properties 14 1 2", "result 14 1 0");
        run(b, 150);
        let firmware_scenarios::assembly::Display::Digits(panel) = &b.display else {
            unreachable!()
        };
        assert_eq!([6, 4].map(|i| panel.borrow().ram[i] & 127), [7, 6], "71 °F");
        ask(b, "get_properties 3 7", "result 3 7 0 22");
        b.sht4x.as_ref().unwrap().borrow_mut().corrupt_crc = true;
        run(b, 1200);
        ask(b, "get_properties 3 1", "result 3 1 -4004");
        b.sht4x.as_ref().unwrap().borrow_mut().corrupt_crc = false;
        run(b, 1200);
        ask(b, "get_properties 3 1 3 7", "result 3 1 0 47 3 7 0 22");
    }
}

fn enter_sleep(b: &mut ProductBoard, idle_hz: u32) {
    let mode_key = usize::from(keys(b.product.id) != Keys::Combined);
    b.set_key(mode_key, true);
    run(b, 200);
    b.set_key(mode_key, false);
    run(b, 50);
    let pitch = b.buzzer.borrow().freq_hz();
    assert!((pitch - 2445.0).abs() < 5.0, "key chirp {pitch} Hz");
    run(b, 55);
    assert!(!b.buzzer.borrow().toggling());
    ask(b, "get_properties 2 4", "result 2 4 0 1");
    assert_eq!(b.fan.borrow().clock_hz(), idle_hz);
}

fn interlocks(b: &mut ProductBoard, idle_hz: u32) {
    ask(b, "set_properties 8 1 true", "result 8 1 0");
    b.set_guard(true);
    run(b, 20);
    assert_eq!(b.fan.borrow().clock_hz(), 0, "contact did not stop drive");
    ask(b, "set_properties 2 1 true", "result 2 1 0");
    let starts = b.fan.borrow().run_episodes;
    b.set_guard(false);
    run(b, 250);
    ask(b, "get_properties 2 1", "result 2 1 0 false");
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert_eq!(b.ee.borrow().data_writes, 0);
    assert_eq!(b.fan.borrow().run_episodes, starts);
    ask(b, "set_properties 2 1 true", "result 2 1 0");
    run(b, 200);
    assert_eq!(b.fan.borrow().run_episodes, starts + 1);
    assert_eq!(b.fan.borrow().clock_hz(), idle_hz);
    let feedback = b.fan.borrow().fg_pulses;
    run(b, 1000);
    assert!(b.fan.borrow().fg_pulses > feedback);
    b.fan.borrow_mut().set_stalled(b.now_ps(), true);
    run(b, 6500);
    assert_eq!(
        b.fan.borrow().clock_hz(),
        0,
        "lost feedback did not stop drive"
    );
    ask(b, "set_properties 2 1 true", "result 2 1 0");
    ask(b, "get_properties 2 1", "result 2 1 0 false");
    assert_eq!(b.fan.borrow().run_episodes, starts + 1);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert_eq!(b.ee.borrow().data_writes, 0);
    ask(b, "get_properties 9 1", "result 9 1 0 0");
    if indexed(b.product.id) {
        assert!(b.host.events.is_empty());
        assert!(!b
            .host
            .lines
            .iter()
            .any(|(_, line)| line.starts_with("properties_changed")));
    }
}

fn reject_updates(b: &mut ProductBoard, expected_hz: u32) {
    // The unqualified loader path must reject every request and keep polling.
    let flash = firmware_scenarios::FlashSnapshot::capture(&b.mcu);
    let starts = b.fan.borrow().run_episodes;
    for command in ["update_fw", "update_fw auto", "update_fw force"] {
        ask(b, command, "error \"command error\" -5001");
        assert_eq!(b.fan.borrow().clock_hz(), expected_hz);
        assert_eq!(b.fan.borrow().run_episodes, starts);
        flash.check(&b.mcu, &[]);
        assert_eq!(b.ee.borrow().data_writes, 0);
    }
}

/// An invalid frame must neither replace nor refresh the last good sample.
fn particle_loss_and_recovery(b: &mut ProductBoard, idle_hz: u32, active_hz: u32) {
    let before = {
        let mut sensor = b.pms.borrow_mut();
        sensor.corrupt_checksum = true;
        sensor.pm25 = 200;
        sensor.frames_sent
    };
    run(b, 2000);
    assert!(b.pms.borrow().frames_sent > before);
    assert_eq!(
        b.fan.borrow().clock_hz(),
        active_hz,
        "accepted a bad checksum"
    );
    // A replacement reading can reach GET before the next ramp step.
    // Only the injected value identifies this specific decoder defect.
    let reading = reply(b, "get_properties 3 4");
    assert_ne!(reading, "result 3 4 0 200", "accepted a bad checksum");
    assert_eq!(reading, "result 3 4 0 74");
    run(b, 3500);
    ask(b, "get_properties 3 4", "result 3 4 -4004");
    run(b, 37_000);
    assert_eq!(b.fan.borrow().clock_hz(), idle_hz);
    {
        let mut sensor = b.pms.borrow_mut();
        sensor.pm25 = 74;
        sensor.corrupt_checksum = false;
    }
    run(b, 2000);
    ask(b, "get_properties 3 4", "result 3 4 0 74");
    run(b, 20_000);
    assert_eq!(b.fan.borrow().clock_hz(), active_hz);
}
