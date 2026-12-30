//! The reference version belongs to a simulated exchange, never to an update.
use crate::{
    Frame, Properties, Reports, Value, numeric,
    session::{Endpoint, Handshake, ReportPolicy},
    wire::Line,
};
use core::fmt::Write;

/// Identity supplied by the selected board profile.
#[derive(Clone, Copy)]
pub struct Identity {
    /// Full MIoT identifier.
    pub model: &'static str,
    /// Four-digit revision used for protocol comparison.
    pub version: &'static str,
    /// BLE product number and BLE protocol revision.
    pub ble: (u16, u16),
}

/// Identity fields in the order selected by a session profile.
#[derive(Clone, Copy)]
pub enum Announcement {
    /// Exact model identifier.
    Model,
    /// MCU revision.
    Version,
    /// BLE product and protocol revision.
    Ble,
}

impl Announcement {
    /// Encode a single field of the given identity.
    pub fn frame(self, id: Identity) -> Option<Frame> {
        let mut line = Line::new();
        match self {
            Self::Model => {
                line.write_str("model ").ok()?;
                line.write_str(id.model)
            }
            Self::Version => {
                line.write_str("mcu_version ").ok()?;
                line.write_str(id.version)
            }
            Self::Ble => {
                line.write_str("ble_config set").ok()?;
                line.field(id.ble.0.into()).ok()?;
                line.write_str(" ").ok()?;
                line.number(miio_device::Number::Revision(id.ble.1))
            }
        }
        .ok()?;
        Some(line.finish())
    }
}

impl Handshake for Identity {
    const NETWORK: bool = true;

    fn announce(self, field: Announcement) -> Option<Frame> {
        field.frame(self)
    }
}

impl<A: Properties> Endpoint<A> for Identity {
    type Event = (u16, u16);

    fn owns(self, unit: &A) -> bool {
        unit.model() == self.model
    }

    fn downlink(self, unit: &mut A, now_ms: u64) {
        unit.downlink(now_ms);
    }

    fn set_cloud(self, unit: &mut A, connected: bool) {
        unit.set_cloud(connected);
    }

    fn set_country(self, unit: &mut A, country: &str) {
        unit.set_country(country);
    }

    fn respond(self, unit: &mut A, line: &str, command: &str) -> Option<Frame> {
        match command {
            "MIIO_model_req" => Announcement::Model.frame(self),
            "MIIO_mcu_version_req" => Announcement::Version.frame(self),
            _ => numeric::reply(line, unit, &self),
        }
    }

    fn take_event(unit: &mut A) -> Option<Self::Event> {
        unit.take_event()
    }

    fn event(self, (service, event): Self::Event) -> Option<Frame> {
        let mut line = Line::new();
        line.write_str("event_occured").ok()?;
        line.address(service, event).ok()?;
        Some(line.finish())
    }

    fn report_policy(unit: &A, confirmed: &A) -> ReportPolicy {
        unit.report_plan(confirmed)
            .map_or(ReportPolicy::Suppressed, ReportPolicy::Numeric)
    }

    fn report_value(unit: &A, siid: u16, piid: u16) -> Result<Value, i32> {
        unit.report_value(siid, piid)
    }

    fn changes(unit: &A, history: &mut Reports<A>) -> Option<Frame> {
        history.numeric_changes(unit, unit.report_fields(), A::report_value)
    }
}
