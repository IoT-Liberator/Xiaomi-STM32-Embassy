//! The peer can supply a fault that has already been detected. No analog
//! threshold, motor pin, protection timing or electrical polarity is assumed.
use crate::registers::{MAILBOX, read, write};
use fan::Fan;
use humidifier::{Decision, Humidifier};
use smartmi_link::{Dialect, Properties, Value};

const INJECTED_FAULT: u32 = MAILBOX + 0x24;
const DECISION: u32 = MAILBOX + 0x28;

/// Codes are observation points for the simulator, never driver commands.
pub trait Simulated: Properties {
    fn decision_code(&self) -> u32;
    fn report_stall(&mut self) {}
}

impl Simulated for Fan {
    fn report_stall(&mut self) {
        Fan::report_stall(self);
    }

    fn decision_code(&self) -> u32 {
        u32::from(self.demand() != fan::Demand::Off)
    }
}

impl Simulated for Humidifier {
    fn decision_code(&self) -> u32 {
        match self.decision() {
            Decision::Off => 0,
            Decision::Requested(_) => 1,
            Decision::Unavailable => 2,
            Decision::Fault(_) => 3,
            Decision::Empty => 4,
            Decision::AtTarget => 5,
        }
    }
}

pub fn observe(unit: &mut impl Simulated) {
    let fault = read(INJECTED_FAULT);
    if fault != 0 {
        if fault == 2 {
            unit.report_stall();
        }
        // Cancel intent, including the off timer. Clearing a simulated
        // trip does not replay a request issued while it was active.
        match unit.model().dialect() {
            Dialect::Legacy => unit.write_legacy("power", Value::Text("off")),
            Dialect::Numeric => unit.write_numeric(2, 1, Value::Bool(false)),
        }
        .unwrap();
        write(DECISION, 6);
    } else {
        write(DECISION, unit.decision_code());
    }
}
