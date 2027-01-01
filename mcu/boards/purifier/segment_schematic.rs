//! Translate the electrical schematic into the cooperative driver's wiring.
//! The motor and buzzer routes remain mandatory. The processor resolves the
//! muxes, and the radio and sensor protocols supply the serial line rates.
//! Each polled I²C client owns one controller. The EEPROM and climate
//! state machines have no shared transaction arbiter (see segment_pins.rs).

#[allow(unused_macros)]
macro_rules! segment_assembly {
    // Revisions share all connections apart from the two button positions.
    (
        revisions {
            $(
                $(#[$doc:meta])* pub const $symbol:ident;
                key: $key:literal, id: $id:literal, revision: $revision:ident $(($rev:literal))?,
                buttons $buttons:tt
            )+
        }
        processor: $family:ident::$chip:ident $processor:tt
        motor $motor:tt
        serial 8N1 idle High $serial:tt
        i2c $i2c:tt
        panel $panel:tt
        interlocks $interlocks:tt
        buzzer $buzzer:tt
        reserved $reserved:tt
    ) => {
        $(segment_assembly! {
            $(#[$doc])* pub const $symbol;
            key: $key, id: $id, revision: $revision $(($rev))?,
            processor: $family::$chip $processor
            motor $motor
            serial 8N1 idle High $serial
            i2c $i2c
            panel $panel
            interlocks $interlocks
            buttons $buttons
            buzzer $buzzer
            reserved $reserved
        })+
    };
    (
        $(#[$doc:meta])* pub const $symbol:ident;
        key: $key:literal, id: $id:literal, revision: $revision:ident $(($rev:literal))?,
        processor: $family:ident::$chip:ident {
            marking: $marking:ident $(($part:literal))?,
            oscillator: Internal, frequency: $frequency:literal MHz,
            rtc: Disabled, reset: $reset:ident, retention: MotorLatch,
        }
        motor {
            drive: $drive:ident on $timer:ident channel $channel:literal ActiveHigh idle Low slew Unchanged,
            feedback: $tach:ident Rising no_pull,
            cutoff: SysTick with IWDG,
        }
        serial 8N1 idle High {
            $uart:ident (tx: $tx:ident, rx: $rx:ident) radio pads Standard transfer DmaRx,
            $pm:ident (tx: $pm_tx:ident, rx: $pm_rx:ident) particle_sensor pads Standard $({
                control: $control:ident initial High BeforeUart fixed,
            })?,
        }
        i2c {
            $($bus:ident (scl: $scl:ident, sda: $sda:ident) standard slew Unchanged internal_pullups true [
                $($device:ident at $address:literal $({ wait: $wait:ident, all_ones: $all_ones:ident })?),+ $(,)?
            ]),+ $(,)?
        }
        $(panel $panel:tt)?
        interlocks {
            door: $door:ident open $level:ident pull Up,
        }
        buttons {
            primary: $primary:ident ActiveLow pull Up key $first:ident,
            secondary: $secondary:ident ActiveLow pull Up key $second:ident,
        }
        buzzer {
            output: $tone:ident on $tone_timer:ident channel $tone_channel:literal Gate ActiveHigh idle Low initial Silent,
        }
        reserved {
            $(hold_low: $held:ident,)?
            $(normal_boot: $strap:ident input High,)?
        }
    ) => {
        $(#[$doc])*
        pub const $symbol: super::Board = {
            use super::*;
            use super::segment_pins::*;
            use processors::$family::$chip as CHIP;
            use processors::resources::{i2c_instance, timer_instance, uart_instance};

            const PRIMARY: (Pin, KeyLabel) = (Pin::named(stringify!($primary)), KeyLabel::$first);
            const SECONDARY: (Pin, KeyLabel) = (Pin::named(stringify!($secondary)), KeyLabel::$second);
            const PINS: SegmentPins = SegmentPins {
                motor: MotorConnection::rising_feedback_no_pull(
                    TimerOutput::active_high_idle_low(
                        Pin::named(stringify!($drive)), timer_instance(stringify!($timer)), $channel,
                    ),
                    Pin::named(stringify!($tach)),
                ),
                radio_uart: UartPins::on(
                    uart_instance(stringify!($uart)), Pin::named(stringify!($tx)),
                    Pin::named(stringify!($rx)), crate::devices::RADIO.baud,
                ),
                particles: ParticleConnection {
                    uart: UartPins::on(
                        uart_instance(stringify!($pm)), Pin::named(stringify!($pm_tx)),
                        Pin::named(stringify!($pm_rx)), crate::devices::PARTICLES.baud,
                    ),
                    control: segment_assembly!(@pad $($control)?),
                },
                i2c: &[$(StandardI2c::pulled_up(
                    i2c_instance(stringify!($bus)),
                    Pin::named(stringify!($scl)), Pin::named(stringify!($sda)),
                    &[$(crate::devices::bind_i2c(crate::devices::$device, $address)),+],
                    segment_assembly!(@measurement $($($wait $all_ones)?)+),
                )),+],
                panel: segment_assembly!(@panel $($panel)?),
                door: DoorContact::pulled_up(Pin::named(stringify!($door)), OpenLevel::$level),
                keys: [PRIMARY.0, SECONDARY.0],
                #[cfg(full_catalogue)]
                key_labels: [PRIMARY.1, SECONDARY.1],
                buzzer: TimerOutput::active_high_idle_low(
                    Pin::named(stringify!($tone)), timer_instance(stringify!($tone_timer)), $tone_channel,
                ),
                held_low: segment_assembly!(@pad $($held)?),
                normal_boot_high: segment_assembly!(@pad $($strap)?),
            };
            Board {
                key: $key, id: $id,
                revision: Evidence::$revision $(($rev))?,
                marking: Evidence::$marking $(($part))?,
                processor: &CHIP,
                clocks: CHIP.clocks.resolve(Oscillator::Internal, $frequency * MEGAHERTZ),
                reset: ResetCircuit::$reset,
                reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
                routing: Routing::Segment(&PINS),
                contacts: Contacts { door: PINS.door.open, lid: None },
                buzzer: Buzzer::Gate,
                stages: Stages::None,
                indicators: &[],
                motor_timer: PINS.motor.drive.timer,
                buses: segment_buses!(PINS),
                particle_control: ParticleControl::Fixed,
            }
        };
    };
    (@pad) => { None };
    (@pad $pin:ident) => { Some(Pin::named(stringify!($pin))) };
    (@measurement) => { None };
    (@measurement $wait:ident $all_ones:ident) => {
        Some(crate::sensors::Sht4xAcquisition {
            wait: drv_sht4x::Wait::$wait,
            all_ones: drv_sht4x::AllOnes::$all_ones,
        })
    };
    (@panel) => { None };
    // The shift driver supports exactly these two electrical sequences.
    // Both prepare data with the clock low and never release the data pad.
    (@panel { gpio msb_first {
        clock: $clock:ident output initial High idle High sample Rising,
        data: $data:ident output initial High idle High,
        frame: data_falling_start data_rising_stop while_clock High,
        ninth_clock: drive_data Low,
    } }) => {
        Some(PanelBus::gpio_msb_first(Pin::named(stringify!($clock)), Pin::named(stringify!($data))))
    };
    (@panel { gpio lsb_first {
        clock: $clock:ident output initial High idle High sample Rising,
        data: $data:ident output initial High idle LastBit,
        strobe: $strobe:ident output initial Low active_low idle High,
    } }) => {
        Some(PanelBus::gpio_lsb_first(
            Pin::named(stringify!($clock)), Pin::named(stringify!($data)), Pin::named(stringify!($strobe)),
        ))
    };
}
