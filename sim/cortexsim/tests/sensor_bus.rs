//! The I2C buses of all five models when a device holds a line, for some clocks or for good, or
//! a transfer is interrupted anywhere (docs/drivers/buses/i2c.md). `functions` has the row that frees
//! a blocked bus.

mod harness;

use harness::unit::{MiioLink, Setup, Unit};

/// A device that never lets go: the unit starts, says what is wrong, runs on, and leaves
/// the stored settings alone, also when the line comes back.
#[test]
fn a_line_held_for_good_costs_the_sensors_and_not_the_settings() {
    let mut u = Unit::new(Setup::default());
    u.on();
    let (power, sound, temperature) = (u.ids().power, u.ids().sound, u.ids().temperature);
    assert!(u.keeps(sound, "false"));
    u.run(3000);
    let stored = u.board.b.ee.borrow().memory.clone();
    let mut u = Unit::silent(Setup::default());
    let bus = u.buses()[0];
    {
        let b = &mut u.board.b;
        b.ee.borrow_mut().memory = stored.clone();
        b.mcu.sys.p.st.i2c_hold(&b.mcu.sys, bus, u32::MAX);
    };
    u.run(15_000);
    assert_eq!(u.get(91, 1), "1", "the host has an answer");
    assert_eq!(u.resets(), 0);
    let faults: u32 = u.get(91, 3).parse().unwrap();
    assert_eq!(faults & 32, 32, "settings memory");
    if matches!(u.id, "mb3" | "mb5" | "vb4") {
        assert_eq!((faults & 8, u.number(temperature)), (8, None), "same bus");
    }
    // It can be used.
    u.set(power.0, power.1, "true");
    u.run(4000);
    assert_eq!(u.get(power.0, power.1), "true");
    u.set(sound.0, sound.1, "true");
    u.board.b.mcu.sys.p.st.i2c_hold(&u.board.b.mcu.sys, bus, 0);
    u.run(8000);
    assert!(u.number(temperature).is_some(), "the sensor is back");
    let now = u.board.b.ee.borrow().memory.clone();
    assert!(now == stored, "the stored settings were overwritten");
}

/// The software may be late at any moment of a transfer: the end of a read does not depend
/// on its speed. The settings are read at the start, one short read after the other.
#[test]
fn no_delay_in_a_transfer_blocks_a_bus() {
    let lost: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..6u64)
            .map(|part| {
                scope.spawn(move || {
                    let mut u = Unit::silent(Setup::default());
                    for step in 0..6000 {
                        {
                            let b = &mut u.board.b;
                            let now = b.mcu.ns() + 300_000 + part * 11_000;
                            b.run_until_ns(now);
                            if !b.mcu.cpu.sleeping {
                                b.mcu.stand_still(true);
                                b.run_until_ns(now + 130_000);
                                b.mcu.stand_still(false);
                            }
                        };
                        for bus in u.buses() {
                            if u.blocked(*bus) {
                                return Some(format!("I2C{bus} blocked, part {part}, step {step}"));
                            }
                        }
                    }
                    u.run(4000);
                    // It was not blocked and freed again either: SDA was never pulled by hand.
                    let by_hand = {
                        let b = &mut u.board.b;
                        let faults = b.mcu.sys.p.soc.i2c_faults.get();
                        let sda = |port, pin| {
                            faults
                                .iter()
                                .any(|f| f.pins.is_some_and(|p| p.1 == (port, pin)))
                        };
                        b.mcu
                            .sys
                            .p
                            .soc
                            .pin_events
                            .borrow()
                            .iter()
                            .filter(|e| !e.level && sda(e.port, e.pin))
                            .count()
                    };
                    if by_hand > 0 {
                        return Some(format!("freed {by_hand} times, part {part}"));
                    }
                    let faults: u32 = u.get(91, 3).parse().unwrap();
                    (faults & 32 != 0).then(|| format!("settings not read, part {part}"))
                })
            })
            .collect();
        runs.into_iter()
            .filter_map(|run| run.join().unwrap())
            .collect()
    });
    assert!(lost.is_empty(), "lost: {lost:?}");
}

/// A sensor bus that is blocked from before the start does not make the start a failed
/// one: the healthy mark comes in its usual time, also when a device never lets go. The
/// longest continuous CPU use after the healthy mark stays below 75 ms.
#[test]
fn a_blocked_bus_does_not_fail_the_start() {
    std::thread::scope(|scope| {
        // The usual start first. SDA held for some clocks, for good, and a controller that
        // is stuck while the program starts. The last one is blocked for good while the unit
        // runs, with a setting to write.
        let runs = [
            ("free", 0),
            ("some clocks", 7),
            ("for good", u32::MAX),
            ("stuck", 1),
            ("while it runs", 0),
        ]
        .map(|(name, clocks)| {
            scope.spawn(move || {
                let mut u = Unit::fresh();
                let buses = u.buses();
                if name != "stuck" {
                    for bus in buses {
                        u.board
                            .b
                            .mcu
                            .sys
                            .p
                            .st
                            .i2c_hold(&u.board.b.mcu.sys, *bus, clocks);
                    }
                } else {
                    u.run(300);
                    for bus in buses {
                        u.board.b.mcu.sys.p.soc.i2c_stick(*bus);
                    }
                }
                let (mut marked, mut busy) = (None, 0);
                let mut since = None;
                for step in 0..75_000 {
                    if name == "while it runs" && step == 25_000 {
                        for (s, p, v) in u.favorite_run() {
                            u.change(s, p, v);
                        }
                        for bus in buses {
                            u.board
                                .b
                                .mcu
                                .sys
                                .p
                                .st
                                .i2c_hold(&u.board.b.mcu.sys, *bus, u32::MAX);
                        }
                        let (s, p, _) = u.favorite_run()[1];
                        u.change(s, p, "1");
                        // The changes took a while in which nobody looked for a rest.
                        since = None;
                    }
                    {
                        let b = &mut u.board.b;
                        let now = b.mcu.ns();
                        b.run_until_ns(now + 200_000);
                        // How long the program goes without a rest once it is up.
                        if b.mcu.cpu.sleeping {
                            since = None;
                        } else if marked.is_some() {
                            busy = busy.max(now - *since.get_or_insert(now));
                        }
                    };
                    if marked.is_none() && u.failed_starts() == Some(0) {
                        marked = Some(u.board.b.mcu.ns() / 1_000_000);
                    }
                }
                assert_eq!(u.resets(), 0, "{name}: a restart");
                assert_eq!(u.get(91, 1), "1", "{name}: no answer");
                (name, marked, busy / 1000)
            })
        });
        let results = runs.map(|run| run.join().unwrap());
        let usual = results[0].1.expect("free: no healthy mark");
        println!("start: {results:?} (healthy mark in ms, longest work without a rest in us)");
        for (name, marked, busy) in results {
            let marked = marked.unwrap_or_else(|| panic!("{name}: no healthy mark"));
            assert!(
                marked <= usual + 1000,
                "{name}: marked after {marked} ms, usually {usual}"
            );
            assert!(busy < 75_000, "{name}: {busy} us without a rest");
        }
    });
}

#[path = "sensor_bus/climate.rs"]
mod climate;

// All supported OLED climate devices implement this freshness contract.
crate::scenarios! { [mb3, meb1, mb5, vb4, za1] {
    climate::temperature_and_humidity_follow_the_sensor_units,
    climate::corrupt_climate_frames_expire_and_valid_measurements_resume,
    climate::a_silent_climate_sensor_raises_and_clears_the_fault,
    climate::a_climate_sensor_silent_from_boot_joins_without_a_reset,
} }

// Periodic SHT3x mode also applies to the native-slot assembly.
mod periodic {
    crate::scenarios! { [mb3, za1] {
        climate::periodic_measurement_resumes_after_the_sensor_loses_its_mode,
    } }
}

mod separate {
    crate::scenarios! { [mb3, meb1, za1] {
        climate::a_blocked_second_bus_leaves_storage_working_and_recovers,
    } }
}

#[path = "sensor_bus/gas.rs"]
mod gas;

mod gas_sensor {
    crate::scenarios! { [meb1, za1] {
        gas::native_tvoc_distinguishes_warmup_zero_and_a_failed_read,
        gas::raw_only_sensor_uses_the_index_without_claiming_native_ppb,
    } }
}

mod gas_start {
    crate::scenarios! { [meb1] {
        gas::unrecognized_sensor_is_never_started_or_repeatedly_probed,
    } }

    crate::scenarios! { [za1] {
        gas::resumes_gas_measurements_after_a_silent_start,
    } }
}
