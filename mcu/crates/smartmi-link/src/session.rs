//! Appliance protocol selection. The common session handles framing, timeouts
//! and acknowledgements, including retries of unconfirmed reports and events.

mod reports;

use crate::{Dialect, Event, Frame, Properties, Protocol, Reference, Startup, legacy, wire::Line};
use miot_session::{
    Announcement, numeric,
    session::{Delivery, Endpoint, Handshake, Session},
};
pub use reports::{Fields, Reports};

#[derive(Clone, Copy)]
pub(crate) struct Profile {
    protocol: &'static Protocol,
    pub(crate) reference: Option<Reference>,
}

impl Handshake for Profile {
    fn announcements(self) -> &'static [Announcement] {
        use Announcement::{Ble, Model, Version};
        match self.reference.map(|r| r.protocol.startup) {
            None => &[Model],
            Some(Startup::VersionFirst) => &[Version, Model, Ble],
            Some(Startup::ModelFirst) => Self::DEFAULT_ORDER,
        }
    }

    fn announce(self, field: Announcement) -> Option<Frame> {
        if let Some(reference) = self.reference {
            field.frame(reference.identity())
        } else {
            use core::fmt::Write;
            let mut line = Line::new();
            write!(line, "model {}", self.protocol.model).ok()?;
            Some(line.finish())
        }
    }
}

impl<A: Properties> Endpoint<A> for Profile {
    type Event = Event;

    fn owns(self, unit: &A) -> bool {
        unit.protocol().model == self.protocol.model
            && unit.protocol().dialect == self.protocol.dialect
    }

    fn respond(self, unit: &mut A, line: &str, command: &str) -> Option<Frame> {
        if self.reference.is_none() || self.protocol.identity_requests {
            match command {
                "MIIO_model_req" => return self.announce(Announcement::Model),
                "MIIO_mcu_version_req" if self.reference.is_some() => {
                    return self.announce(Announcement::Version);
                }
                _ => {}
            }
        }
        match self.protocol.dialect {
            Dialect::Numeric => numeric::reply(line, unit, &self),
            Dialect::Legacy => legacy::reply(command, unit),
        }
    }

    fn take_event(unit: &mut A) -> Option<Event> {
        unit.take_event()
    }

    fn event(self, Event::FanStalled: Event) -> Option<Frame> {
        Line::from_line(match self.protocol.dialect {
            Dialect::Legacy => "event fault \"motor_stuck\"",
            Dialect::Numeric => "event_occured 6 1 6 \"stuck\"",
        })
    }

    fn changes(unit: &A, history: &mut Delivery<A, Event>) -> Option<Frame> {
        match unit.report_fields() {
            Fields::Numeric(fields) => history.numeric_changes(unit, fields, A::read_numeric),
            Fields::Legacy(fields) => reports::legacy_changes(history, unit, fields),
        }
    }
}

/// MCU side of a Smartmi UART exchange. Only a solicited command can change state.
pub struct Link(Session<Profile>);

impl Link {
    /// Start a model-only session without claiming a particular MCU version.
    pub const fn new(protocol: &'static Protocol) -> Self {
        Self(Session::new(Profile {
            protocol,
            reference: None,
        }))
    }

    /// Simulate a specific reference revision, including the version and BLE lines.
    pub const fn simulate(reference: Reference) -> Self {
        Self(Session::new(Profile {
            protocol: reference.protocol,
            reference: Some(reference),
        }))
    }

    /// Advance the transmit side, including timeouts for an unanswered exchange.
    pub fn poll(&mut self, now_ms: u64) -> Option<Frame> {
        self.0.poll(now_ms)
    }

    /// Feed one radio UART byte. Send any returned response before polling.
    pub fn receive(
        &mut self,
        byte: u8,
        now_ms: u64,
        properties: &mut impl Properties,
    ) -> Option<Frame> {
        self.0.receive(byte, now_ms, properties)
    }
}
