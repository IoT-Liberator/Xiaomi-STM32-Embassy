//! An opening cancels automatic restart on transfer boards even when the
//! control loop cannot withdraw the last ON request before a watchdog reset.

use crate::harness::{
    run_ends::End,
    unit::{Contact, MiioLink, Unit},
};
use cortexsim_core::{board::Board, soc::I2cRef};

// Read the actual EEPROM, independently of the application's layout decoder.
fn saved_power(u: &mut Unit) -> u32 {
    let field = u.expected().power_bytes;
    let mut bytes = [0; 4];
    bytes[..field.len()].copy_from_slice(&u.board.b.ee.borrow().memory[field]);
    u32::from_le_bytes(bytes)
}

fn starts(u: &mut Unit) -> u64 {
    u.board.b.fan.borrow().run_episodes
}

#[track_caller]
fn stays_off(u: &mut Unit, before: u64) {
    let id = u.id;
    let (s, p) = u.ids().power;
    assert_eq!(starts(u), before, "{id}: stale ON restarted the motor");
    assert_eq!(u.clock(), 0, "{id}: motor clock");
    assert_eq!(u.get(s, p), "false", "{id}: stale power request");
    for &(port, pin) in u.expected().air_treatment_pins {
        assert!(
            !u.transfer().mcu.sys.p.st.level(port, pin),
            "{id}: air treatment resumed"
        );
    }
}

#[test]
fn watchdog_preserves_the_contact_policy() {
    for &contact in Contact::fitted() {
        let mut u = Unit::running();
        let id = u.id;
        let clock = u.clock();
        u.hang();
        contact.set(&mut u, true);
        u.run(20);
        assert_eq!(u.clock(), 0, "{id}: did not stop");
        let before = starts(&mut u);
        contact.set(&mut u, false);
        assert_eq!(saved_power(&mut u), 1, "{id}: test needs saved ON");
        u.run(16_000);
        assert_eq!(u.resets(), 1, "{id}: expected watchdog reset");
        let why = u.board.b.reset_log[0].1;
        assert!(matches!(why, "IWDG" | "FWDGT"), "{id}: reset by {why}");
        if u.id == "mb3" {
            let (s, p) = u.ids().power;
            assert_eq!(u.clock(), clock, "3H must resume after closure");
            assert_eq!(u.get(s, p), "true");
            continue;
        }
        stays_off(&mut u, before);
        assert_eq!(saved_power(&mut u), 0, "{id}: OFF was never saved");
        // Only power was revoked. A new ON restores the favorite and can
        // itself survive a later, unrelated warm reset.
        u.on();
        assert_eq!(u.clock(), clock, "{id}: lost the favorite");
        u.transfer().pin_reset();
        u.run(8_000);
        assert_eq!(u.clock(), clock, "{id}: still inhibiting a fresh ON");
    }
}

/// Mask the motor executor alone to isolate a short rising edge. The timer
/// gate has not expired when NRST arrives. Only EXTI could have stopped it.
pub fn a_contact_edge_before_the_motor_tick_survives_reset() {
    for &contact in Contact::fitted() {
        let mut u = Unit::running();
        let irq = u.expected().motor_irq;
        u.hang();
        let sys = u.transfer().mcu.sys.clone();
        let offset = 4 * (irq / 32);
        let bit = 1 << (irq % 32);
        sys.p.probe_write(&sys, 0xe000_e180 + offset, 4, bit);
        assert_eq!(sys.p.probe_read(&sys, 0xe000_e100 + offset, 4) & bit, 0);
        contact.set(&mut u, true);
        u.run(1);
        contact.set(&mut u, false);
        assert_eq!(u.clock(), 0);
        assert_eq!(saved_power(&mut u), 1);
        let before = starts(&mut u);
        u.transfer().pin_reset();
        u.run(8_000);
        stays_off(&mut u, before);
    }
}

/// Remove just the 0x50 peer. The controller handles the opening, but
/// cannot write OFF. Keep the peer missing through one complete reboot.
pub fn an_unwritable_eeprom_cannot_revive_a_cancelled_request() {
    let mut u = Unit::running();
    let sys = u.transfer().mcu.sys.clone();
    let peer: I2cRef = u.transfer().ee.clone();
    let (bus, (address, eeprom)) = {
        let mut buses = sys.p.soc.i2c_devs.borrow_mut();
        let (bus, index) = buses
            .iter()
            .enumerate()
            .find_map(|(bus, devices)| {
                let index = devices.iter().position(|(addr, device)| {
                    *addr == 0x50 && std::rc::Rc::ptr_eq(device, &peer)
                })?;
                Some((bus, index))
            })
            .expect("EEPROM is attached at 0x50");
        (bus, buses[bus].remove(index))
    };
    u.door(true);
    u.run(100);
    let before = starts(&mut u);
    u.door(false);
    u.run(1_000);
    stays_off(&mut u, before);
    assert_eq!(saved_power(&mut u), 1);

    u.end(End::Fault);
    u.run(8_000);
    assert_eq!(u.resets(), 1);
    assert_eq!(u.transfer().reset_log[0].1, "SYSRESETREQ");
    stays_off(&mut u, before);
    sys.attach_i2c(bus, address, eeprom);
    assert_eq!(saved_power(&mut u), 1);
    u.transfer().pin_reset();
    u.run(8_000);
    stays_off(&mut u, before);
    assert_eq!(saved_power(&mut u), 0);
}
