//! Typed selectors for the active catalogue. Expansion makes every selected
//! declaration provide its bindings, and keeps missing profiles out of ARM
//! compilation. Host tools see every profile including simulation-only ones.
use crate::{Board, Target, boards::Routing, catalogue::*, outputs::OutputProfile, wire};

macro_rules! selectors {
    ($($name:ident => $module:ident,)*) => {
        /// Product identity, available independently of its I/O adapter.
        #[cfg_attr(not(any($($module),*)), non_exhaustive)]
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Model {
            $(#[cfg($module)] #[doc=stringify!($module)] $name,)*
        }

        impl Model {
            /// Enabled product identities in registry order.
            pub const ALL: &[Self] = &[$(#[cfg($module)] Self::$name,)*];

            /// Product specification, independent of the build environment.
            pub const fn product(self) -> &'static Product {
                match self { $(#[cfg($module)] Self::$name => &$module::PRODUCT,)* }
            }

            const fn control(self) -> &'static Option<wire::Product> {
                match self {
                    $(#[cfg($module)] Self::$name => {
                        static CONTROL: Option<wire::Product> = match Model::$name.target() {
                            Target::Buffered(model) => Some($module::PRODUCT.control(model)),
                            Target::Polled(_) => None,
                        };
                        &CONTROL
                    },)*
                }
            }
        }
    };
}
crate::registry::products!(selectors);

impl Model {
    /// Select the adapter required by the product's physical routing.
    pub const fn target(self) -> Target {
        match self.product().board.routing {
            Routing::Hal(_) => Target::Buffered(BufferedModel(self)),
            Routing::Segment(_) => Target::Polled(PolledModel(self)),
        }
    }

    /// Require buffered routing when the caller has an independent expectation.
    /// A different routing in the declaration is a configuration error.
    pub const fn expect_buffered(self) -> BufferedModel {
        self.target().buffered().expect("expected buffered routing")
    }
}

/// A selected product with buffered peripheral handles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BufferedModel(Model);

impl BufferedModel {
    /// Enabled buffered products in registry order.
    pub fn all() -> impl Iterator<Item = Self> {
        Target::all().filter_map(Target::buffered)
    }

    /// The selected identity.
    pub const fn model(self) -> Model {
        self.0
    }

    /// Product specification.
    pub const fn product(self) -> &'static Product {
        self.0.product()
    }

    /// Board implementation selected by this product.
    pub const fn hardware(self) -> Hardware {
        self.product().board.hardware()
    }

    /// Enclosure artwork and input roles.
    pub const fn panel(self) -> Panel {
        self.product().panel()
    }

    /// Persistent record schema.
    pub const fn settings_map(self) -> SettingsMap {
        match self.product().storage {
            Storage::Records(map) => map,
            Storage::Sparse(_) => panic!("record map missing"),
        }
    }

    pub(crate) const fn control(self) -> &'static wire::Product {
        match self.0.control() {
            Some(control) => control,
            None => unreachable!(),
        }
    }

    pub(crate) const fn outputs(self) -> OutputProfile {
        self.product().outputs
    }
}

/// A selected product with directly polled peripheral registers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PolledModel(Model);

impl PolledModel {
    /// The selected identity.
    pub const fn model(self) -> Model {
        self.0
    }
}

// A HAL adapter needs one independently identified board for pin and
// register expectations. New products on that PCB reuse its adapter.
macro_rules! assemblies {
    ($($name:ident => $module:ident $feature:literal,)*) => {
        /// Physical wiring supported by the typed HAL.
        #[cfg_attr(all(not(full_catalogue),not(any($(feature=$feature),*))),non_exhaustive)]
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        pub enum Hardware {
            $(#[cfg(any(full_catalogue,feature=$feature))] #[doc=$feature] $name,)*
        }
        impl Hardware {
            /// Components of the physical assembly.
            pub const fn board(self)->&'static Board {
                match self { $(#[cfg(any(full_catalogue,feature=$feature))] Self::$name=> &crate::boards::$module,)* }
            }
        }
    };
}
assemblies! {
    AcM6B01 => AC_M6_B01 "wiring-ac-m6-b01",
    Meb1Board => MEB1_BOARD "wiring-meb1",
    Mb5Board => MB5_BOARD "wiring-mb5",
    AcM15ScB01 => AC_M15_SC_B01 "wiring-ac-m15-sc-b01",
    Za1Board => ZA1_BOARD "wiring-za1",
}
