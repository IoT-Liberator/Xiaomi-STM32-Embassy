//! Typed selectors for the active catalogue. Expansion makes every selected
//! declaration provide its bindings, and keeps missing profiles out of ARM
//! compilation. Host tools see every profile including simulation-only ones.
use crate::{Board, Target, catalogue::*, outputs::OutputProfile, wire};
macro_rules! selectors {
    (buffered: $($name:ident => $module:ident $feature:literal $path:literal,)* ;
     numeric: $($short:ident => $segment:ident $option:literal $location:literal,)*) => {
        /// Purifiers with buffered radio and panel control bindings.
        #[cfg_attr(not(any($(product=$feature),*)),non_exhaustive)]
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        pub enum Model {
            $(#[cfg(product=$feature)] #[doc=$feature] $name,)*
        }
        impl Model {
            /// Enabled selectors in scenario-column order.
            pub const ALL:[Self;0 $(+ cfg!(product=$feature) as usize)*]=[
                $(#[cfg(product=$feature)] Self::$name,)*
            ];
            /// Product specification, independent of the build environment.
            pub const fn product(self)->&'static Product {
                match self { $(#[cfg(product=$feature)] Self::$name=> &$module::PRODUCT,)* }
            }
            /// Board implementation selected by this product.
            pub const fn hardware(self)->Hardware {
                self.product().board.hardware()
            }
            /// Enclosure artwork and input roles.
            pub const fn panel(self)->Panel {
                self.product().panel()
            }
            /// Persistent record schema.
            pub const fn settings_map(self)->SettingsMap {
                self.product().controlled().settings
            }
            pub(crate) const fn control(self)->&'static wire::Product {
                match self { $(#[cfg(product=$feature)] Self::$name=> &$module::CONTROL,)* }
            }
            pub(crate) const fn outputs(self)->OutputProfile {
                self.product().controlled().outputs
            }
        }
        /// Segment panel application bindings.
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        pub enum SegmentBoard {
            $(#[cfg(product=$option)] #[doc=$option] $short,)*
        }
        impl Target {
            /// Applications for the observed transfer-only contract.
            pub const SEGMENTS:[Self;0 $(+cfg!(product=$option) as usize)*]=[
                $(#[cfg(product=$option)] Self::Segments(SegmentBoard::$short),)*
            ];
            /// Resolve a build selector to its product.
            pub const fn product(self)->&'static Product {
                match self {
                    Self::Oled(model)=>model.product(),
                    $(#[cfg(product=$option)] Self::Segments(SegmentBoard::$short)=> &$segment::PRODUCT,)*
                }
            }
        }
    };
}
crate::registry::products!(selectors);

// A HAL adapter needs one independently identified board for pin and
// register expectations. New products on that PCB reuse its adapter.
macro_rules! assemblies {
    ($($name:ident => $module:ident $feature:literal $fixture:ident,)*) => {
        /// Physical wiring supported by the typed HAL.
        #[cfg_attr(all(not(full_catalogue),not(any($(feature=$feature),*))),non_exhaustive)]
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        pub enum Hardware {
            $(#[cfg(any(full_catalogue,feature=$feature))] #[doc=$feature] $name,)*
        }
        impl Hardware {
            /// Reference product for independent assembly fixtures.
            #[cfg(full_catalogue)]
            pub const fn reference(self)->Model {
                match self { $(#[cfg(any(full_catalogue,feature=$feature))] Self::$name=> Model::$fixture,)* }
            }
            /// Components of the physical assembly.
            pub const fn board(self)->&'static Board {
                match self { $(#[cfg(any(full_catalogue,feature=$feature))] Self::$name=> &crate::boards::$module,)* }
            }
        }
    };
}
assemblies! {
    AcM6B01 => AC_M6_B01 "wiring-ac-m6-b01" Mb3,
    Meb1Board => MEB1_BOARD "wiring-meb1" Meb1,
    Mb5Board => MB5_BOARD "wiring-mb5" Mb5,
    AcM15ScB01 => AC_M15_SC_B01 "wiring-ac-m15-sc-b01" Vb4,
    Za1Board => ZA1_BOARD "wiring-za1" Za1,
}
