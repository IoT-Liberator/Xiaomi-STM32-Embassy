//! A radio identity is independent of the PCB, MCU part and execution environment.
//! Reference MCU versions are announcement data, never update eligibility.
use crate::Dialect;
use miot_session::Identity;

/// Order of the individually acknowledged startup announcements.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Startup {
    /// Model, MCU version, BLE configuration.
    ModelFirst,
    /// MCU version, model, BLE configuration.
    VersionFirst,
}

/// Reference announcement data for a single observed MCU application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Revision {
    /// Four-digit MCU version.
    pub version: &'static str,
    /// BLE version, which need not equal the MCU version.
    pub ble_version: u16,
}

/// Radio contract declared by the product. A model can have several MCU versions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Protocol {
    /// Exact Xiaomi model name on the wire.
    pub model: &'static str,
    /// Command and property syntax.
    pub dialect: Dialect,
    /// BLE product number in the announcement.
    pub ble_product: u16,
    /// Observed MCU and BLE version pairs.
    pub revisions: &'static [Revision],
    /// Announcement order for a versioned exchange.
    pub startup: Startup,
    /// The reference answers explicit requests for its identity after startup.
    pub identity_requests: bool,
}

impl Protocol {
    /// Bind one observed version to the product that announced it.
    pub fn reference(&'static self, version: &str) -> Option<Reference> {
        let revision = self.revisions.iter().find(|r| r.version == version)?;
        Some(Reference {
            protocol: self,
            revision,
        })
    }
}

/// A version selected from one protocol declaration. Other products can
/// announce the same MCU version with a different model and BLE identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reference {
    pub(crate) protocol: &'static Protocol,
    revision: &'static Revision,
}

impl Reference {
    /// The product's radio contract.
    pub const fn protocol(self) -> &'static Protocol {
        self.protocol
    }

    /// The selected revision.
    pub const fn revision(self) -> &'static Revision {
        self.revision
    }

    pub(crate) const fn identity(self) -> Identity {
        Identity {
            model: self.protocol.model,
            version: self.revision.version,
            ble: (self.protocol.ble_product, self.revision.ble_version),
        }
    }
}
