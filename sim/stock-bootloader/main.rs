//! Loader decisions and transfers on CortexSim's STM32F412.
//! The stand-ins are built locally. Tests marked ignored require a private
//! capture and must never print it, including on assertion failures.
mod host;
mod image;
mod machine;

fn loader(captured: bool) -> &'static [u8] {
    if captured {
        image::stock()
    } else {
        image::standin()
    }
}

/// Apply the same observations to the public stand-in and the captured
/// bootloader. Only the latter needs a local reader-supplied image.
macro_rules! both_loaders {
    ($($name:ident => $case:ident($($arg:expr),*);)*) => {
        pub(super) const SHARED:&[&str]=&[$(stringify!($name)),*];
        mod public {
            const CAPTURED: bool = false;
            use super::*;
            $(#[test] fn $name(){ $case(crate::loader(CAPTURED),$($arg),*) })*
        }
        mod captured {
            const CAPTURED: bool = true;
            use super::*;
            $(#[test] #[ignore="requires a local 3H flash capture"]
            fn $name(){ $case(crate::loader(CAPTURED),$($arg),*) })*
        }
    };
}
mod application;
mod compare;
mod decision;
mod interruption;
mod models;
mod observation;
mod privacy;
mod transfer;
