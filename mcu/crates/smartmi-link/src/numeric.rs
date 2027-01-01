//! The shared parser handles batches. Each application maps its own observed
//! error replies in a versioned session. Model-only sessions use generic errors.
use crate::{Properties, Value, session::Profile};
use miot_session::numeric::{Numeric, WriteStatus};

impl<A: Properties> Numeric<A> for Profile {
    fn read(&self, unit: &A, siid: u16, piid: u16) -> Result<Value, i32> {
        match unit.read_numeric(siid, piid) {
            Err(status) if self.reference.is_some() => Err(unit.read_error(status)),
            other => other,
        }
    }

    fn write(&self, unit: &mut A, siid: u16, piid: u16, value: Value) -> WriteStatus {
        match unit.write_numeric(siid, piid, value) {
            Ok(()) => WriteStatus::Accepted(unit.numeric_mask(siid, piid)),
            Err(status) if self.reference.is_some() => unit.write_error(siid, piid, status),
            Err(status) => WriteStatus::Rejected(status),
        }
    }
}
