//! Touch key on I2C3. The controller raises PC7 when the key state changes; the task then reads
//! the status register, and keeps polling it while the key is held so that a long press is seen.
//!
//! An absent or failing controller (the bench board has none) ends each read in a bus error.
//! The key then counts as released, and after an error the task waits before it reads again, so
//! a floating interrupt line cannot keep the bus busy.
use embassy_futures::select::select;
use embassy_stm32::{
    exti::ExtiInput,
    i2c::{I2c, Master},
    mode::{Async, Blocking},
};
use embassy_time::{Duration, Timer};
use purifier_core::button::{Button, Press};

/// Back-off after a bus error, in milliseconds.
const ERROR_BACKOFF_MS: u64 = 1_000;

fn read_touched(i2c: &mut I2c<'static, Blocking, Master>) -> Result<bool, ()> {
    let mut status = [0u8; 1];
    i2c.blocking_write_read(
        board_3h::TOUCH_ADDR,
        &[board_3h::TOUCH_STATUS_REG],
        &mut status,
    )
    .map(|()| status[0] & 1 != 0)
    .map_err(|_| ())
}

#[embassy_executor::task]
pub async fn touch_task(
    mut i2c: I2c<'static, Blocking, Master>,
    mut irq: ExtiInput<'static, Async>,
) {
    let mut key = Button::new(board_3h::TOUCH);
    let mut errors = 0u32;
    // The first sample only sets the starting state, so a key held at start is not a press.
    let start = read_touched(&mut i2c).unwrap_or(false);
    let _ = key.sample(
        purifier_core::Instant::from_millis(embassy_time::Instant::now().as_millis()),
        start,
    );
    let mut held = start;
    loop {
        if held {
            // While held, poll; an edge only shortens the wait.
            let _ = select(
                irq.wait_for_rising_edge(),
                Timer::after(Duration::from_millis(board_3h::TOUCH_POLL_MS)),
            )
            .await;
        } else {
            irq.wait_for_rising_edge().await;
        }
        let now_ms = embassy_time::Instant::now().as_millis();
        let read = read_touched(&mut i2c);
        let touched = match read {
            Ok(touched) => touched,
            Err(()) => {
                errors = errors.saturating_add(1);
                if errors.is_power_of_two() {
                    defmt::warn!("touch: I2C3 errors: {}", errors);
                }
                false
            }
        };
        held = touched;
        let before = key.level();
        let press = key.sample(purifier_core::Instant::from_millis(now_ms), touched);
        if let (Some(was), Some(now)) = (before, key.level())
            && was != now
        {
            crate::oled::key(ui_3h::input::Key::Touch, now, now_ms);
        }
        if let Some(press) = press {
            match press {
                Press::Short => defmt::info!("touch: short"),
                Press::Long => defmt::info!("touch: long"),
            }
            if crate::button::BUTTON_PRESSES
                .try_send((now_ms, board_3h::TOUCH_ID, press))
                .is_err()
            {
                defmt::warn!("touch press dropped");
            }
        }
        if read.is_err() {
            Timer::after(Duration::from_millis(ERROR_BACKOFF_MS)).await;
        }
    }
}
