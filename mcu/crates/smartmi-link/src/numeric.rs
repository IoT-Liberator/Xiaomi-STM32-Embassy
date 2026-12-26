//! Revision-specific status codes. Model-only sessions retain generic errors.
use crate::{Model, Properties, Revision, Value, code, session::Profile};
use miot_session::numeric::{Numeric, WriteStatus};

impl<A: Properties> Numeric<A> for Profile {
    fn read(&self, unit: &A, siid: u16, piid: u16) -> Result<Value, i32> {
        match unit.read_numeric(siid, piid) {
            Err(code::NOT_FOUND) if self.revision.map(Revision::model) == Some(Model::Za5) => {
                Err(-4005)
            }
            other => other,
        }
    }

    fn write(&self, unit: &mut A, siid: u16, piid: u16, value: Value) -> WriteStatus {
        let Err(status) = unit.write_numeric(siid, piid, value) else {
            return WriteStatus::Accepted(unit.numeric_mask(siid, piid));
        };
        match (self.revision.map(Revision::model), status) {
            // ZA5 omits the address only for a single missing setter.
            (Some(Model::Za5), code::NOT_WRITABLE | code::UNKNOWN) => {
                WriteStatus::NoHandler(status)
            }
            (Some(Model::Za5), code::BAD_VALUE) => WriteStatus::Rejected(-4003),
            (Some(Model::Ca4), code::BAD_VALUE)
                if matches!((siid, piid), (2, 1 | 5 | 6) | (5, 2)) =>
            {
                WriteStatus::Rejected(-4002)
            }
            _ => WriteStatus::Rejected(status),
        }
    }
}
