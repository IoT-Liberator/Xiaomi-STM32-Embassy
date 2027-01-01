//! Local controls and presentation. panel.rs consumes timestamped key
//! samples, applies actions and publishes pictures when an OLED is fitted.
//! The motor supervisor runs independently of the keys and display.
//! From this directory, keys.rs acquires physical inputs and panel.rs calls
//! crates/ui/src/panel/product.rs. Follow crates/ui/src/keys/panel.rs for
//! gestures, crates/purifier-core/src/panel/effect.rs for controller requests,
//! effects.rs for device actions and display.rs for the OLED transfer task.
#[cfg(oled)]
mod display;
mod effects;
pub(crate) mod keys;
pub(crate) mod panel;
