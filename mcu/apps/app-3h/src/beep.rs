//! Connect the shared tone scheduler to the board's buzzer.
pub use panel_service::BeepRequest;
use panel_service::BuzzerRequests;

static BUZZER: BuzzerRequests = BuzzerRequests::new();

pub fn request(request: BeepRequest) {
    BUZZER.request(request);
}

#[embassy_executor::task]
pub async fn beep_task(mut buzzer: board_3h::buzzer::Buzzer) {
    BUZZER.drive(board_3h::BEEP, |on| buzzer.set(on)).await
}
