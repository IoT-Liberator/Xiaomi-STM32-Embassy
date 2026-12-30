//! Queue the selected notes without holding up input or display recovery.
use purifier_profiles::tone::Tone;
use purifier_ui::panel::{BeepRequest, BuzzerRequests};

static BUZZER: BuzzerRequests = BuzzerRequests::new();

pub fn tone(tone: Tone) {
    BUZZER.request(BeepRequest::Play(
        tone.notes(purifier::sounds(crate::MODEL)),
    ));
}

pub fn silence() {
    BUZZER.request(BeepRequest::Silence);
}

#[embassy_executor::task]
pub async fn play(mut speaker: purifier_boards::Speaker) {
    BUZZER
        .drive(|request| match request {
            BeepRequest::Play(notes) => speaker.start(notes),
            BeepRequest::Silence => {
                speaker.stop();
                false
            }
        })
        .await
}
