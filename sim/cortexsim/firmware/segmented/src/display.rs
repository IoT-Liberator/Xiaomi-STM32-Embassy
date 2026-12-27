//! The two-wire panel shifts MSB first with a ninth clock. The three-wire
//! panel shifts LSB first with an active-low strobe and fixed addresses.
use crate::registers::output;
use purifier::SegmentDisplay as Display;
use purifier_boards::PanelBus;

fn send(bus: PanelBus, bytes: &[u8]) {
    output(bus.clock, true);
    output(bus.data, true);
    output(bus.strobe.unwrap_or(bus.data), false);
    for byte in bytes {
        for i in 0..8 {
            output(bus.clock, false);
            let bit = if bus.strobe.is_some() { i } else { 7 - i };
            output(bus.data, byte & (1 << bit) != 0);
            output(bus.clock, true);
        }
        if bus.strobe.is_none() {
            output(bus.clock, false);
            output(bus.data, false);
            output(bus.clock, true);
        }
    }
    output(bus.strobe.unwrap_or(bus.data), true);
}

pub fn show(bus: PanelBus, frame: Display) {
    if bus.strobe.is_some() {
        send(bus, &[0x44]);
        for (i, value) in frame.ram.into_iter().enumerate() {
            send(bus, &[0xc0 + i as u8, value]);
        }
    } else {
        send(bus, &[0x40]);
        let mut bytes = [0xc0; 15];
        bytes[1..].copy_from_slice(&frame.ram);
        send(bus, &bytes);
    }
    send(bus, &[0x80 | (u8::from(frame.on) << 3) | frame.level]);
}
