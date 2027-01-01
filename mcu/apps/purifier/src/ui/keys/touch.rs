//! IRQ-driven touch key. The controller raises its IRQ when the key state changes; the task reads
//! the status register, and keeps polling it while the key is held so that a long press is seen.
//!
//! An absent or failing controller ends each read in a bus error.
//! The key then counts as released, and after an error the task waits before it reads again, so
//! a floating interrupt line cannot keep the bus busy.
use crate::runtime::shared_bus::SharedBus;
use embassy_futures::select::select;
use embassy_time::{Duration, Timer};
use embedded_hal::i2c::I2c;
use purifier_boards::keys::TouchInput;
use purifier_core::button::Press;
use purifier_ui::panel::KeyInput;

/// Back-off after a bus error, in milliseconds.
const ERROR_BACKOFF_MS: u64 = 1_000;

async fn read_touched(i2c: &SharedBus, address: u8) -> Result<bool, ()> {
    // IRQ edges and hold polling remain independent of other clients. Only
    // this single bounded transfer shares the controller with them.
    let mut bus = i2c.lock().await;
    let mut status = [0u8; 1];
    bus.0
        .write_read(
            address,
            &[purifier_boards::keys::TOUCH_STATUS_REG],
            &mut status,
        )
        .map(|()| status[0] & 1 != 0)
        .map_err(|_| ())
}

#[embassy_executor::task]
pub(super) async fn touch_task(i2c: &'static SharedBus, mut irq: TouchInput) {
    let address = const {
        crate::MODEL
            .product()
            .board
            .i2c_address(purifier_profiles::devices::TOUCH)
    }
    .expect("IRQ touch controller must be declared");
    let mut key = KeyInput::new(purifier_ui::keys::Key::Touch, purifier_boards::keys::TOUCH);
    let mut errors = 0u32;
    // The first sample only sets the starting state, so a key held at start is not a press.
    let start = read_touched(i2c, address).await.unwrap_or(false);
    let _ = key.sample(embassy_time::Instant::now().as_millis(), start);
    let mut held = start;
    loop {
        if held {
            // While held, poll; an edge only shortens the wait.
            let _ = select(
                irq.wait_for_rising_edge(),
                Timer::after(Duration::from_millis(purifier_boards::keys::TOUCH_POLL_MS)),
            )
            .await;
        } else {
            irq.wait_for_rising_edge().await;
        }
        purifier_boards::retained_state::note_step(purifier_core::boot::step::KEYS);
        let now_ms = embassy_time::Instant::now().as_millis();
        let read = read_touched(i2c, address).await;
        let touched = match read {
            Ok(touched) => touched,
            Err(()) => {
                errors = errors.saturating_add(1);
                if errors.is_power_of_two() {
                    defmt::warn!("touch: I2C errors: {}", errors);
                }
                false
            }
        };
        held = touched;
        let (edge, press) = key.sample(now_ms, touched);
        if let Some(edge) = edge {
            super::edge(edge).await;
        }
        // Press classifies the sample for logging. The panel chooses the action.
        match press {
            Some(Press::Short) => defmt::info!("touch: short"),
            Some(Press::Long) => defmt::info!("touch: long"),
            None => {}
        }
        if read.is_err() {
            Timer::after(Duration::from_millis(ERROR_BACKOFF_MS)).await;
        }
    }
}
