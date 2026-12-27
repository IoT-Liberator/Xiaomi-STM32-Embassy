//! Appliance protocol selection. The common session handles framing, timeouts
//! and acknowledgements, including retries of unconfirmed reports and events.

mod reports;

use crate::{Dialect, Event, Frame, Model, Properties, Revision, legacy, wire::Line};
use miot_session::{
    Announcement, numeric,
    session::{Delivery, Endpoint, Handshake, Session},
};
pub use reports::{Fields, Reports};

#[derive(Clone, Copy)]
pub(crate) struct Profile {
    model: Model,
    pub(crate) revision: Option<Revision>,
}

impl Handshake for Profile {
    fn announcements(self) -> &'static [Announcement] {
        use Announcement::{Ble, Model, Version};
        match self.revision {
            None => &[Model],
            Some(Revision::Ca4V17) => &[Version, Model, Ble],
            Some(_) => Self::DEFAULT_ORDER,
        }
    }

    fn announce(self, field: Announcement) -> Option<Frame> {
        if let Some(revision) = self.revision {
            field.frame(revision.identity())
        } else {
            use core::fmt::Write;
            let mut line = Line::new();
            write!(line, "model {}", self.model.id()).ok()?;
            Some(line.finish())
        }
    }
}

impl<A: Properties> Endpoint<A> for Profile {
    type Event = Event;

    fn owns(self, unit: &A) -> bool {
        unit.model() == self.model
    }

    fn respond(self, unit: &mut A, line: &str, command: &str) -> Option<Frame> {
        // CA4 announces its identity at startup but rejects both downlink requests.
        if self.revision != Some(Revision::Ca4V17) {
            match command {
                "MIIO_model_req" => return self.announce(Announcement::Model),
                "MIIO_mcu_version_req" if self.revision.is_some() => {
                    return self.announce(Announcement::Version);
                }
                _ => {}
            }
        }
        match self.model.dialect() {
            Dialect::Numeric => numeric::reply(line, unit, &self),
            Dialect::Legacy => legacy::reply(command, unit),
        }
    }

    fn take_event(unit: &mut A) -> Option<Event> {
        unit.take_event()
    }

    fn event(self, Event::FanStalled: Event) -> Option<Frame> {
        Line::from_line(match self.model.dialect() {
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
    pub const fn new(model: Model) -> Self {
        Self(Session::new(Profile {
            model,
            revision: None,
        }))
    }

    /// Simulate a specific reference revision, including the version and BLE lines.
    pub const fn simulate(revision: Revision) -> Self {
        Self(Session::new(Profile {
            model: revision.model(),
            revision: Some(revision),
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
