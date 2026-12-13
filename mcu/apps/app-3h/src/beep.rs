//! Thread-mode buzzer scheduling.
use embassy_futures::select::{Either, select};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
};
use embassy_time::{Instant, Timer};
use purifier_core::beep::Beeper;

pub enum BeepRequest {
    Chirp,
    Silence,
}
static CHIRPS: Channel<CriticalSectionRawMutex, BeepRequest, 4> = Channel::new();
static CONTROL: Signal<CriticalSectionRawMutex, BeepRequest> = Signal::new();

pub fn request(request: BeepRequest) {
    match request {
        BeepRequest::Chirp => {
            let _ = CHIRPS.try_send(request);
        }
        _ => CONTROL.signal(request),
    }
}
fn apply(beeper: &mut Beeper, request: BeepRequest) {
    let now = purifier_core::Instant::from_millis(Instant::now().as_millis());
    match request {
        BeepRequest::Chirp => beeper.chirp(now),
        BeepRequest::Silence => {
            while CHIRPS.try_receive().is_ok() {}
            beeper.silence();
        }
    }
}
#[embassy_executor::task]
pub async fn beep_task(mut buzzer: board_3h::buzzer::Buzzer) {
    let mut beeper = Beeper::new(board_3h::BEEP);
    loop {
        while let Ok(request) = CHIRPS.try_receive() {
            apply(&mut beeper, request);
        }
        if let Some(request) = CONTROL.try_take() {
            apply(&mut beeper, request);
        }
        let out = beeper.poll(purifier_core::Instant::from_millis(
            Instant::now().as_millis(),
        ));
        buzzer.set(out.sounding);
        let incoming = async {
            match select(CONTROL.wait(), CHIRPS.receive()).await {
                Either::First(r) | Either::Second(r) => r,
            }
        };
        if let Some(next) = out.next {
            if let Either::First(request) =
                select(incoming, Timer::at(Instant::from_millis(next.as_millis()))).await
            {
                apply(&mut beeper, request);
            }
        } else {
            apply(&mut beeper, incoming.await);
        }
    }
}
