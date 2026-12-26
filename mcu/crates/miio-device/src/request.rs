//! What a line of the host asks for: the properties of a SET with their values, and the state of
//! its network. The line parser makes them, the caller reads them from [`crate::Device`].

/// A scalar the map accepts on a writable property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrittenValue {
    /// `true` or `false`.
    Bool(bool),
    /// A decimal integer in `i32` range.
    Int(i32),
    /// A quoted string; [`crate::Device::pending_text`] holds the first one of the batch.
    Text,
    /// Present on the wire, not a bool, integer or string.
    Unsupported,
}

/// One property inside `down set_properties`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyWrite {
    /// Service id.
    pub siid: u16,
    /// Property id.
    pub piid: u16,
    /// Lexical value.
    pub value: WrittenValue,
}

impl PropertyWrite {
    pub(crate) const EMPTY: Self = Self {
        siid: 0,
        piid: 0,
        value: WrittenValue::Unsupported,
    };
}

/// Network token from `down MIIO_net_change`. The names are the ESP32's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetState {
    /// `unprov`.
    Unprov,
    /// `uap`.
    Uap,
    /// `offline`.
    Offline,
    /// `local`.
    Local,
    /// `cloud`.
    Cloud,
    /// `updating`.
    Updating,
    /// `stop`.
    Stop,
}

/// A `down set_properties` waiting for per-property statuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingRequest {
    /// Nothing to apply.
    None,
    /// [`crate::Device::pending_set_len`] properties. Unsettled statuses stay rejected.
    Set,
    /// One `down action`; see [`crate::Device::action`]. Unsettled, it is answered
    /// [`crate::code::UNKNOWN`].
    Action,
}
