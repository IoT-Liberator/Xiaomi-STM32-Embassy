//! Polling adapter for the independent MotorLoop. Sample contact and
//! feedback before accepting a key release or applying a UART request.
use super::{Appliance, Numeric, Polling, Rpm};
use purifier_core::{
    Door, Drive, Instant, Output, StallState,
    motor::{MotorLoop, MotorStep, RpmSupervisor},
};

impl Polling {
    /// Sample before accepting key releases. A press spanning a fault cannot
    /// restart the rotor. Coasting edges still reach the radio RPM meter.
    #[inline(never)]
    pub fn drive_hz(&mut self, app: &mut Appliance<Numeric>, now_ms: u64, high: bool) -> u16 {
        let tach_pulses = u32::from(!self.feedback_high && high);
        self.feedback_high = high;
        app.advance_telemetry(now_ms);
        let requested = app.demand_rpm(now_ms, self);
        let motor = self.motor.get_or_insert_with(|| motor_supervisor(app));
        let mut port = PolledMotor {
            // Only a fresh local press can remove the application latch.
            acknowledged: motor.latched() && !app.motor_latched(),
            app,
            requested,
            tach_pulses,
        };
        let applied = motor.drive(Instant::from_millis(now_ms), &mut port);
        if self.wear.due(now_ms, matches!(applied, Drive::Run(_))) {
            let local = purifier_core::profile::AirSample {
                pm25: app.io.sensors.pm.map(|(_, value)| value),
                coarse: self.coarse(now_ms),
            };
            if let Some(wear) = purifier_core::filter::Wear::from_band(true, local.band()) {
                app.io.usage.second(wear);
            }
        }
        match applied {
            Drive::Run(rpm) => rpm.whole_hz(),
            Drive::Stop => 0,
        }
    }
}

/// The foreground loop owns the pins, so this adapter needs neither an
/// interrupt mailbox nor a second task. The next register write uses the
/// returned drive. Only the complete foreground loop can feed the watchdog.
struct PolledMotor<'a> {
    app: &'a mut Appliance<Numeric>,
    requested: Option<Rpm>,
    tach_pulses: u32,
    acknowledged: bool,
}

impl MotorStep<Rpm> for PolledMotor<'_> {
    fn door(&mut self, _: Instant) -> Door {
        if self.app.io.motor.open {
            Door::Open
        } else {
            Door::Closed
        }
    }

    fn pulses(&mut self) -> u32 {
        self.tach_pulses
    }

    fn measured(&mut self, rpm: u16) {
        self.app.io.telemetry.rpm = rpm;
    }

    fn requested(&self) -> Option<Rpm> {
        // A wire-level change within one timer step cannot consume the
        // 500 ms interval reserved for an actual change of clock.
        self.requested.and_then(|rpm| Rpm::new(rpm.whole_hz_rpm()))
    }

    fn take_clear(&mut self) -> bool {
        self.acknowledged
    }

    fn apply(&mut self, _: Door, decision: Output<Rpm>) -> Drive<Rpm> {
        decision.drive
    }

    fn report(&mut self, decision: Output<Rpm>, _: Drive<Rpm>, _: bool) {
        self.app.io.motor.backoff = matches!(decision.stall, StallState::Backoff { .. });
        if decision.stall == StallState::Latched && !self.app.motor_latched() {
            self.app.stall();
        }
    }
}

/// Both timers take whole Hz. Direct RPM includes the full Favorite wire
/// range. Indexed boards use their calibrated endpoints for every mode.
fn motor_supervisor(app: &Appliance<Numeric>) -> MotorLoop<RpmSupervisor> {
    let board = app.io.board;
    let safety = RpmSupervisor::validated(Some(*board.motor_limits));
    MotorLoop::start(safety, board.pulses_per_rev, app.motor_latched())
}
