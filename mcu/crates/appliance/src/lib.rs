//! Vocabulary shared by appliance declarations and build tools.
//! Each family owns its controls, display choices and operating modes.
#![no_std]
#![forbid(unsafe_code)]

/// Scheduler for the application. This choice carries no control policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Execution {
    /// Independent tasks with interrupt-driven I/O.
    AsyncTasks,
    /// Bounded, nonblocking work on each scheduler pass.
    Cooperative,
}

/// A missing observation does not establish that a component is absent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Evidence<T> {
    /// Identified directly.
    Confirmed(T),
    /// Consistent with observations, awaiting confirmation.
    Inferred(T),
    /// No defensible identification yet.
    Unknown,
}

impl<T: Copy> Evidence<T> {
    #[must_use]
    /// A value, if available. Match the enum to distinguish the evidence level.
    pub const fn value(self) -> Option<T> {
        match self {
            Self::Confirmed(value) | Self::Inferred(value) => Some(value),
            Self::Unknown => None,
        }
    }
}

/// A selector identifies a product configuration. The PCB and the radio
/// identifier are owned by the board and protocol declarations respectively.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Identity {
    /// Build and inspection selector.
    pub id: &'static str,
    /// Commercial name.
    pub name: &'static str,
    /// Marking of the finished appliance, independent of the PCB.
    pub model_number: Evidence<&'static str>,
}
