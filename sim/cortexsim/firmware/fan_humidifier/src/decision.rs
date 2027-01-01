//! The peer can supply a fault that has already been detected. No analog
//! threshold, motor pin, protection timing or electrical polarity is assumed.
use crate::registers::{MAILBOX, read, write};
use fan::{Fan, PanelAction};
use humidifier::{Decision, Humidifier};
use smartmi_link::Properties;

const INJECTED_FAULT: u32 = MAILBOX + 0x24;
const HELD_STOP: u32 = MAILBOX + 0x88;
const PANEL: u32 = MAILBOX + 0x74;
const DECISION: u32 = MAILBOX + 0x28;

/// Codes are observation points for the simulator, never driver commands.
pub trait Simulated: Properties {
    const PANEL_INPUT: bool;
    fn decision_code(&self) -> u32;
    fn trip(&mut self, stall: bool);
    fn sample_stop(&mut self) {}
    fn panel_action(&mut self, _: PanelAction) -> Option<u8> {
        None
    }
}

impl Simulated for Fan {
    const PANEL_INPUT: bool = true;
    fn sample_stop(&mut self) {
        // The level is sampled again after each command, including an
        // unlock. Legacy power is volatile and never dirties the journal.
        self.sample_held_stop(read(HELD_STOP) == 1);
    }

    fn panel_action(&mut self, action: PanelAction) -> Option<u8> {
        self.panel(action)
    }

    fn trip(&mut self, stall: bool) {
        if stall {
            self.report_stall();
        } else {
            self.cancel_request();
        }
    }

    fn decision_code(&self) -> u32 {
        u32::from(self.demand() != fan::Demand::Off)
    }
}

impl Simulated for Humidifier {
    const PANEL_INPUT: bool = false;
    fn trip(&mut self, _: bool) {
        self.cancel_request();
    }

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

pub fn reset_panel() {
    write(HELD_STOP, 0);
    write(PANEL, 0);
}

/// Consume the request even when inhibited. Clearing a fault must never
/// start a unit on the strength of a gesture made during the fault.
pub fn take_panel() -> Option<PanelAction> {
    let code = read(PANEL);
    if code == 0 {
        return None;
    }
    write(PANEL, 0);
    if read(INJECTED_FAULT) != 0 {
        return None;
    }
    Some(match code {
        1 => PanelAction::Speed,
        2 => PanelAction::Swing,
        3 => PanelAction::Stop,
        _ => return None,
    })
}

pub fn observe(unit: &mut impl Simulated) {
    let fault = read(INJECTED_FAULT);
    if fault != 0 {
        // A trip cancels demand without acknowledging a radio command
        // or overwriting an earlier checkpoint awaiting storage.
        unit.trip(fault == 2);
        write(DECISION, 6);
    } else {
        unit.sample_stop();
        write(DECISION, unit.decision_code());
    }
}
