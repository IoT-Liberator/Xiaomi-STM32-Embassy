//! The only framebuffer, display reset and SPI owner. A stalled transfer
//! can replace pending pictures but never delays the handling of key input.
//! In boards/purifier-boards/src/drivers, display.rs selects the controller
//! and oled.rs owns the SPI transaction. Screen::tick in crates/ui/src/panel
//! renders the snapshot and submits changed bands.
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::Instant;
use purifier_boards::Oled;
use purifier_ui::panel::{PanelUpdate, Screen};

pub(super) static DISPLAY: Signal<CriticalSectionRawMutex, PanelUpdate> = Signal::new();

#[embassy_executor::task]
pub(super) async fn display(oled: Oled) {
    let mut device = oled.connect().await;
    let mut screen = Screen::new();
    let mut errors = 0u32;
    loop {
        let mut update = DISPLAY.wait().await;
        purifier_boards::retained_state::note_step(purifier_core::boot::step::DISPLAY);
        if screen
            .tick(&mut device, &mut update, || Instant::now().as_millis())
            .await
            .is_err()
        {
            errors = errors.saturating_add(1);
            if errors.is_power_of_two() {
                defmt::warn!("oled: transfer errors: {}", errors);
            }
        }
    }
}
