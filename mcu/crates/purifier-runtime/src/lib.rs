//! One pass of the control loop, without executor, peripherals or storage format: the readings and
//! the supervisor's state go in, the wanted speed and what to report come out. [`Cycle`] is for
//! the 3H, [`NominalCycle`] for the other four models. The control loop of each application
//! calls them.
#![no_std]
#![forbid(unsafe_code)]
use core::future::Future;
use embassy_futures::select::{Either3, Either4, select3, select4};
use link_service::SupervisorLevels;

mod curve_run;
mod fresh_readings;
mod hz_cycle;
mod rpm_cycle;
pub use hz_cycle::{Cycle, Effects};
pub use rpm_cycle::{NominalCycle, NominalEffects};

/// The winning wakeup. A UART win still requires draining the other mailboxes.
pub type Wake<U, P, T, E> = Either4<U, Either3<P, T, E>, (), ()>;

/// Select the UART, source queues, supervisor change or deadline in firmware polling order.
pub async fn wait<U, P, T, E>(
    uart: impl Future<Output = U>,
    pm: impl Future<Output = P>,
    climate: impl Future<Output = T>,
    effect: impl Future<Output = E>,
    supervisor: impl Future<Output = ()>,
    timer: impl Future<Output = ()>,
) -> Wake<U, P, T, E> {
    select4(uart, select3(pm, climate, effect), supervisor, timer).await
}

/// Atomically sampled supervisor conditions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Supervisor {
    /// Levels now.
    pub now: SupervisorLevels,
    /// Edges since the previous sample, including short pulses.
    pub seen: SupervisorLevels,
}

impl Supervisor {
    fn inhibits(self) -> bool {
        self.now.latched
            || self.now.door_open
            || self.now.stall_backoff
            || self.seen.latched
            || self.seen.door_open
            || self.seen.stall_backoff
    }
}

/// Inputs after applying any newly restored settings and this pass's UART bytes.
#[derive(Default, Clone, Copy)]
pub struct Inputs {
    /// Monotonic time.
    pub now_ms: u64,
    /// Persistent settings are settled, including the absent-storage case.
    pub nv_handed_over: bool,
    /// Independent motor supervision.
    pub supervisor: Supervisor,
    /// Sample time and PM2.5.
    pub pm: Option<(u64, u16)>,
    /// Sample time, temperature in tenths of a degree and humidity in permille.
    pub climate: Option<(u64, (i16, u16))>,
}
