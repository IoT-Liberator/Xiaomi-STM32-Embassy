//! The particle connection can host a fitted sensor or a scenario's UART peer.
//! Keep its place in the device event order across substitutions.
use crate::devices::{Device, Io};
use cortexsim_core::soc::{PinEvent, WaveEvent};
use std::cell::RefCell;
use std::rc::Rc;

type DeviceHandle = Rc<RefCell<dyn Device>>;

#[derive(Clone)]
pub(super) struct ParticleDevice(Rc<RefCell<DeviceHandle>>);

impl ParticleDevice {
    pub(super) fn new(device: DeviceHandle) -> Self {
        Self(Rc::new(RefCell::new(device)))
    }

    pub(super) fn replace(&self, device: DeviceHandle) {
        self.0.replace(device);
    }
}

impl Device for ParticleDevice {
    fn pin(&mut self, io: &Io, event: &PinEvent) {
        self.0.borrow().borrow_mut().pin(io, event);
    }

    fn wave(&mut self, io: &Io, event: &WaveEvent) {
        self.0.borrow().borrow_mut().wave(io, event);
    }

    fn uart(&mut self, io: &Io, index: usize, byte: u8, cycle: u64) {
        self.0.borrow().borrow_mut().uart(io, index, byte, cycle);
    }

    fn next_ps(&self) -> Option<u64> {
        self.0.borrow().borrow().next_ps()
    }

    fn act(&mut self, io: &Io, now_ps: u64) {
        self.0.borrow().borrow_mut().act(io, now_ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::UartPeer;
    use cortexsim_core::{chip::STM32F412RE, mcu::Mcu, soc::UartByte};
    use cortexsim_devices::Devices;

    #[test]
    fn replacement_detaches_the_original_particle_responder() {
        let mcu = Mcu::new(&STM32F412RE);
        let original = Rc::new(RefCell::new(UartPeer::new(6, 0, 9600)));
        let replacement = Rc::new(RefCell::new(UartPeer::new(6, 0, 9600)));
        let slot = ParticleDevice::new(original.clone());
        let mut devices = Devices::default();
        devices.push(Rc::new(RefCell::new(slot.clone())));

        let transmit = |byte| {
            mcu.sys.p.st.uart_tx.borrow_mut()[6].push(UartByte { cycle: 0, byte });
            devices.deliver(&mcu.sys, |_| {});
        };
        transmit(0x11);
        slot.replace(replacement.clone());
        transmit(0x43);

        assert_eq!(original.borrow().received, [0x11]);
        assert_eq!(replacement.borrow().received, [0x43]);
    }
}
