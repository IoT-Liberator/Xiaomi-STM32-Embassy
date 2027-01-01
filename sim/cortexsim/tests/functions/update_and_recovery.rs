//! Rows of model_expectations.md: the way into an update, and the way out of a blocked bus and
//! a hang.

use crate::harness::unit::{MiioLink, Setup, Unit};

impl Unit {
    /// The next transfer finds the fault: a changed setting for the memory, on the 3H the
    /// touch key for the other bus. The climate sensor is read all the time.
    fn use_buses(&mut self) {
        let sound = self.ids().sound;
        let value = if self.get(sound.0, sound.1) == "true" {
            "false"
        } else {
            "true"
        };
        self.set(sound.0, sound.1, value);
        for on in [true, false] {
            if self.board.b.dedicated_touch.is_some() {
                self.board.touch(on);
            }
            self.run(200);
        }
    }
}

/// Update of the controller at the request of the host.
pub fn update_at_the_request_of_the_host() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    assert!(u.clock() > 0);
    assert_eq!(u.resets(), 0);
    u.host().queue.push_back("down update_fw".into());
    // The Elite asks for the file first, which this host does not have.
    u.run(if u.id == "meb1" { 8000 } else { 3000 });
    // A watchdog reset must not masquerade as an intentional handoff.
    {
        let b = &mut u.board.b;
        assert_eq!(b.reset_log.len(), 1);
        assert_eq!(b.reset_log[0].1, "SYSRESETREQ");
        b.clock() == 0
    }
}

/// Free a blocked sensor bus, running and at the start.
pub fn free_a_blocked_sensor_bus() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let (temperature, sound) = (u.ids().temperature, u.ids().sound);
    // A device that holds the line, and a controller that never sees the bus free.
    for bus in u.buses() {
        for clocks in [1, 5, 9, 0] {
            if clocks == 0 {
                u.board.b.mcu.sys.p.soc.i2c_stick(*bus)
            } else {
                u.board
                    .b
                    .mcu
                    .sys
                    .p
                    .st
                    .i2c_hold(&u.board.b.mcu.sys, *bus, clocks)
            };
            u.use_buses();
            u.run(7000);
            if u.blocked(*bus) || u.number(temperature).is_none() {
                return false;
            }
        }
    }
    // Settings are written again.
    assert!(u.keeps(sound, "true"));
    u.run(3000);
    let writes = u.board.b.ee.borrow().data_writes;
    assert!(u.keeps(sound, "false"));
    u.run(3000);
    let written = u.board.b.ee.borrow().data_writes > writes;
    // The next start finds the line held, and the settings all the same.
    let stored = u.board.b.ee.borrow().memory.clone();
    let mut again = Unit::silent(Setup::default());
    let bus = again.buses()[0];
    {
        let b = &mut again.board.b;
        b.ee.borrow_mut().memory = stored;
        b.mcu.sys.p.st.i2c_hold(&b.mcu.sys, bus, 6);
    };
    again.run(12_000);
    let power = again.ids().power;
    written
        && again.get(power.0, power.1) == "true"
        && again.get(sound.0, sound.1) == "false"
        && again.number(temperature).is_some()
}

/// Start again after a hang.
pub fn start_again_after_a_hang() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(7000);
    let at = u.endless_loop();
    u.board.b.mcu.cpu.regs.r[15] = at;
    let _ = u.board.b.run_ms(8000);
    u.resets() > 0
}
