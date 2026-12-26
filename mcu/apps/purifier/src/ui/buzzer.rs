//! Connect the shared tone scheduler to the board's buzzer.
pub use purifier_ui::panel::BeepRequest;
use purifier_ui::panel::BuzzerRequests;

static BUZZER: BuzzerRequests = BuzzerRequests::new();

pub fn request(request: BeepRequest) {
    BUZZER.request(request);
}

#[embassy_executor::task]
pub async fn beep_task(mut buzzer: purifier_boards::buzzer::Buzzer) {
    BUZZER
        .drive(purifier_boards::BEEP, |on| buzzer.set(on))
        .await
}
