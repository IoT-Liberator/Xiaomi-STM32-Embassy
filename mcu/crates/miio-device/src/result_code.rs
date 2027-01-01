//! The result codes of a GET, a SET and an action. The code that answers a request and the caller
//! that settles one take them from here.

/// Stock result codes (v17, `docs/protocols/miio/properties.md`).
pub mod code {
    /// Accepted.
    pub const OK: i32 = 0;
    /// GET: the property is not in the device's list.
    pub const NOT_FOUND: i32 = -4001;
    /// SET: the property is listed but cannot be written.
    pub const NOT_WRITABLE: i32 = -4002;
    /// SET or action: the id is not handled.
    pub const UNKNOWN: i32 = -4003;
    /// GET or handler: the state does not allow it, or the value is not available.
    pub const FAILED: i32 = -4004;
    /// SET: the value is out of range or the wrong type.
    pub const BAD_VALUE: i32 = -4005;
    /// SET (service 91): the generation or revision it was based on is not the current one.
    pub const STALE: i32 = -4006;
}
