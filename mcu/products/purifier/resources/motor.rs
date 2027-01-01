//! Bind the electrical command to the selected timer clock at composition time.
use crate::motor::{Drive, MotorProfile, Period, Tick};
use bus_config::Clocks;
use purifier_core::fan::RpmTimer;

pub(super) const fn resolve(drive: Drive, clocks: Clocks) -> MotorProfile {
    match drive {
        Drive::Pulse(pulse) => MotorProfile {
            limits: Some(*pulse.limits),
            minimum_start_ms: 0,
            open: pulse.open,
            restart: pulse.restart,
            codec: RpmTimer::WholeHz32 {
                timer_hz: clocks.timer,
            },
            pulses_per_rev: pulse.pulses_per_rev,
        },
        Drive::Timer(timed) => MotorProfile {
            limits: None,
            minimum_start_ms: timed.minimum_start_ms,
            open: timed.open,
            restart: timed.restart,
            pulses_per_rev: timed.pulses_per_rev,
            codec: match timed.period {
                Period::Direct { counter_hz } => RpmTimer::Direct16 {
                    psc: clocks.prescaler(counter_hz),
                    counter_hz,
                },
                Period::WholeHz { nominal_hz, tick } => {
                    let psc = clocks.prescaler(nominal_hz);
                    RpmTimer::Truncated16 {
                        psc: match tick {
                            Tick::Nominal => psc,
                            Tick::ExtraClock => psc
                                .checked_add(1)
                                .expect("motor tick exceeds timer prescaler"),
                        },
                        numerator: nominal_hz,
                    }
                }
            },
        },
    }
}
