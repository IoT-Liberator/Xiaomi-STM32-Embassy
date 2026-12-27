//! The peer can supply a fault that has already been detected. No analog
//! threshold, motor pin, protection timing or electrical polarity is assumed.
use crate::registers::{MAILBOX, read, write};
use fan::{Fan, PanelAction};
use humidifier::{Decision, Humidifier};
use smartmi_link::{Dialect, Properties, Value};

const INJECTED_FAULT: u32 = MAILBOX + 0x24;
const PANEL: u32 = MAILBOX + 0x74;
const DECISION: u32 = MAILBOX + 0x28;

/// Codes are observation points for the simulator, never driver commands.
pub trait Simulated: Properties {
    fn decision_code(&self) -> u32;
    fn report_stall(&mut self) {}
    fn panel_action(&mut self, _: PanelAction) -> Option<u8> {
        None
    }
}

impl Simulated for Fan {
    fn panel_action(&mut self, action: PanelAction) -> Option<u8> {
        self.panel(action)
    }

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

pub fn discard_panel() {
    write(PANEL, 0);
}

/// Consume the request even when inhibited. Clearing a fault must never
/// start a unit on the strength of a gesture made during the fault.
pub fn take_panel(unit: &mut impl Simulated) -> Option<u8> {
    let code = read(PANEL);
    if code == 0 {
        return None;
    }
    discard_panel();
    if read(INJECTED_FAULT) != 0 {
        return None;
    }
    unit.panel_action(match code {
        1 => PanelAction::Speed,
        2 => PanelAction::Swing,
        3 => PanelAction::Stop,
        _ => return None,
    })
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
