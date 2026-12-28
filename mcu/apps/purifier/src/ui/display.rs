//! Product artwork and SPI output for the panel with sampled keys.
//! The controller posts snapshots. Only this task waits for display DMA.
use embassy_time::Instant;
use purifier_ui::panel::ProductPanel;
#[cfg(hardware = "meb1")]
use purifier_ui::panel::art::ELITE as ART;
#[cfg(hardware = "mb5")]
use purifier_ui::panel::art::FOUR as ART;
#[cfg(hardware = "vb4")]
use purifier_ui::panel::art::FOUR_PRO as ART;
#[cfg(hardware = "za1")]
use purifier_ui::panel::art::SMARTMI as ART;

pub(crate) fn panel() -> ProductPanel {
    let mut panel = ProductPanel::new(purifier::product(crate::MODEL), &ART);
    panel.ui().boot(Instant::now().as_millis());
    panel
}

use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use purifier_ui::panel::{PanelOutput, PanelUpdate};
pub(crate) static DISPLAY: Signal<CriticalSectionRawMutex, PanelUpdate> = Signal::new();

#[embassy_executor::task]
pub(crate) async fn display(mut oled: purifier_boards::Oled) {
    let mut output = PanelOutput::new(purifier_ui::Profile::new(
        purifier::product(crate::MODEL).speeds.manual_rpm.is_some(),
        &ART,
    ));
    loop {
        let update = DISPLAY.wait().await;
        let _ = output
            .tick(Instant::now().as_millis(), update, &mut oled)
            .await;
    }
}
