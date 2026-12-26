//! Named reports use the same acknowledgement history as numeric reports.
use super::{Delivery, Event, Frame, Line, Link, Properties};
use core::fmt::Write;

/// The application selects fields and their wire order. Read-only telemetry
/// that is unavailable is omitted until a valid reading arrives.
pub enum Fields {
    /// Service and property IDs following `properties_changed`.
    Numeric(&'static [(u16, u16)]),
    /// Property names following `props`.
    Legacy(&'static [&'static str]),
}

/// State of the radio's view of an appliance. Keep one per session.
pub struct Reports<A>(Delivery<A, Event>);

impl<A: Properties> Reports<A> {
    /// Treat the initial settings as the baseline for subsequent changes.
    pub fn new(initial: &A) -> Self {
        Self(Delivery::new(initial))
    }

    /// Process one byte and use an empty downlink slot for change reporting.
    pub fn receive(
        &mut self,
        link: &mut Link,
        byte: u8,
        now_ms: u64,
        state: &mut A,
    ) -> Option<Frame> {
        self.0.receive(&mut link.0, byte, now_ms, state)
    }
}

pub(super) fn legacy_changes<A: Properties>(
    history: &mut Delivery<A, Event>,
    state: &A,
    fields: &[&str],
) -> Option<Frame> {
    let mut line = Line::new();
    let mut any = false;
    line.write_str("props").ok()?;
    for (index, &name) in fields.iter().enumerate() {
        if let Some(value) = history.changed(index, state, |a| a.read_legacy(name)) {
            write!(line, " {name} ").ok()?;
            line.value(value).ok()?;
            any = true;
        }
    }
    any.then(|| line.finish())
}
