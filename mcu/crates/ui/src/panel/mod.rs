//! Input and display services. Each board owns the concrete bus, keys and timers.

pub(crate) mod sources;
pub use sources::{Presentation, SourceView};
mod screen;
pub use screen::Screen;

mod input;
pub use input::{KeyInput, SerialGestures};

#[cfg(feature = "embassy")]
mod outputs;
#[cfg(feature = "embassy")]
pub use outputs::{BeepRequest, BuzzerRequests, IndicatorRequests};
mod mailbox;
pub use mailbox::Mailbox;

mod controls;
mod product;
pub use crate::{Status, art, screens::TempUnit};
pub use controls::{Controls, Effect, HeldKey, Hold, Host};
pub use product::{PanelOutput, PanelUpdate, ProductPanel, live_status, status};
