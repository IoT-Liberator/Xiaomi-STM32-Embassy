//! Input and display services. Each board owns the concrete bus, keys and timers.

pub(crate) mod sources;
pub use sources::{Presentation, SourceView};
mod screen;
pub use screen::Screen;

mod input;
pub use input::{Edge, KeyInput, SerialGestures};

#[cfg(feature = "embassy")]
mod outputs;
#[cfg(feature = "embassy")]
pub use outputs::{BeepRequest, BuzzerRequests};

mod controls;
mod product;
pub use crate::{
    Effect,
    keys::{Controls, Input},
};
pub use crate::{Status, art, screens::TempUnit};
pub use product::{PanelUpdate, ProductPanel, live_status, status};
