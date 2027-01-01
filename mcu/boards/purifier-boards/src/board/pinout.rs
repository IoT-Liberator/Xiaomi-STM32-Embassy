//! One declaration supplies HAL ownership, direct register access and EXTI masks.
//! Channel numbers in the maps are one-based as in the peripheral manual.
//! The board reads bus instances from the same routing declaration. The HAL
//! checks pin routing when `purifier-boards/src/init.rs` consumes Pins.
// build/bindings.rs projects EXTI, motor trigger, DMA and priority selections.
include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
pub(crate) use bind_schematic;
include!("../../../purifier/schematic.rs");
include!("../../../board.rs");
pub(crate) use {board, connect};

// Early faults can precede timer initialization. Only touch a clocked timer.
macro_rules! enabled {
    (TIM2) => {
        pac::RCC.apb1enr().read().tim2en()
    };
    (TIM3) => {
        pac::RCC.apb1enr().read().tim3en()
    };
    (TIM4) => {
        pac::RCC.apb1enr().read().tim4en()
    };
    (TIM5) => {
        pac::RCC.apb1enr().read().tim5en()
    };
}
pub(super) use enabled;

// Use the same one-based channel for the HAL pin and the PAC register index.
macro_rules! fan_route {
    (2) => {
        pub(crate) fn fan_channels<T, U>(pin: T) -> (Option<T>, Option<U>) {
            (Some(pin), None)
        }
    };
    (3) => {
        pub(crate) fn fan_channels<T, U>(pin: U) -> (Option<T>, Option<U>) {
            (None, Some(pin))
        }
    };
}
pub(super) use fan_route;

// The PAC uses a different debug register on each processor family;
// the selected timer determines which freeze bit to set in that register.
macro_rules! freeze_timer {
    ($w:ident, TIM2) => {
        $w.set_tim2(true)
    };
    ($w:ident, TIM3) => {
        $w.set_tim3(true)
    };
    ($w:ident, TIM4) => {
        $w.set_tim4(true)
    };
    ($w:ident, TIM5) => {
        $w.set_tim5(true)
    };
}
pub(super) use freeze_timer;

// Compare the numeric bus declaration with the HAL/PAC instance supplied by the
// wiring. STM32 names these peripherals SPI1 through SPI6.
pub(super) const fn display_bus_matches(controller: &str, instance: u8) -> bool {
    match controller.as_bytes() {
        [b'S', b'P', b'I', number @ b'1'..=b'6'] => *number - b'0' == instance,
        _ => false,
    }
}

const _: () = {
    assert!(display_bus_matches("SPI1", 1));
    assert!(display_bus_matches("SPI2", 2));
    assert!(!display_bus_matches("SPI1", 2));
};

// Claim SPI and DMA only if a display is electrically attached. The two
// setup phases preserve reset and reader ordering on current assemblies.
macro_rules! display_binding {
    () => {
        type DisplayPins = ();
        pub(crate) struct PreparedDisplay;

        pub(crate) fn prepare_display((): DisplayPins) -> PreparedDisplay {
            PreparedDisplay
        }
        pub(crate) fn enable_display(_: PreparedDisplay) -> Option<crate::drivers::Oled> {
            None
        }
    };
    ($spi:ident, $sck:ident, $mosi:ident, $cs:ident, $dc:ident, $reset:ident, $dma:ident, $irq:ident) => {
        embassy_stm32::bind_interrupts!(struct DisplayIrq {
            $irq => embassy_stm32::dma::InterruptHandler<peripherals::$dma>;
        });

        const DISPLAY: bus_config::SpiPort = crate::clocks::timing::BUSES.spi
            .expect("OLED bus and pin declaration");
        const DISPLAY_TIMING: bus_config::Spi = DISPLAY.resolve(crate::clocks::CLOCKS);
        fn display_config() -> embassy_stm32::spi::Config {
            use embassy_stm32::{gpio::Speed, rcc, spi, time::Hertz};
            let mut config = spi::Config::default();
            config.gpio_speed = const {
                match DISPLAY.pads.slew {
                    bus_config::SpiSlew::Medium => Speed::Medium,
                    #[cfg(stm32f4)]
                    bus_config::SpiSlew::High => Speed::High,
                    #[cfg(not(stm32f4))]
                    bus_config::SpiSlew::High => panic!("SPI GPIO has no high slew on this peripheral map"),
                    bus_config::SpiSlew::VeryHigh => Speed::VeryHigh,
                }
            };
            // Ask HAL for the selected divider in its clock domain.
            let kernel = rcc::frequency::<peripherals::$spi>();
            config.frequency = Hertz(kernel.0 / DISPLAY_TIMING.divider);
            config.mode = match DISPLAY.device.mode {
                bus_config::SpiMode::Mode0 => spi::MODE_0,
                bus_config::SpiMode::Mode3 => spi::MODE_3,
            };
            config
        }
        const _: () = assert!(
            super::pinout::display_bus_matches(stringify!($spi), DISPLAY.instance),
            "OLED bus declaration disagrees with the SPI peripheral in the board wiring",
        );

        type DisplayPins = (
            Peri<'static, peripherals::$spi>,
            Peri<'static, peripherals::$sck>,
            Peri<'static, peripherals::$mosi>,
            Peri<'static, peripherals::$cs>,
            Peri<'static, peripherals::$dc>,
            Peri<'static, peripherals::$reset>,
            Peri<'static, peripherals::$dma>,
        );

        pub(crate) struct DisplayPrepared {
            spi: Peri<'static, peripherals::$spi>,
            sck: Peri<'static, peripherals::$sck>,
            mosi: Peri<'static, peripherals::$mosi>,
            cs: Peri<'static, peripherals::$cs>,
            dc: Peri<'static, peripherals::$dc>,
            reset: embassy_stm32::gpio::Output<'static>,
            dma: Peri<'static, peripherals::$dma>,
        }
        type PreparedDisplay = Option<DisplayPrepared>;

        pub(crate) fn prepare_display(pins: DisplayPins) -> PreparedDisplay {
            use embassy_stm32::gpio::{Level, Output, Speed};
            let (spi, sck, mosi, cs, dc, reset, dma) = pins;
            matches!(
                crate::board::ACTIVE_TARGET.product().ui,
                purifier_profiles::catalogue::Ui::Oled(_),
            )
            .then(|| DisplayPrepared {
                spi,
                sck,
                mosi,
                cs,
                dc,
                reset: Output::new(reset, Level::Low, Speed::Low),
                dma,
            })
        }

        pub(crate) fn enable_display(pins: PreparedDisplay) -> Option<crate::drivers::Oled> {
            use embassy_stm32::gpio::{Level, Output, Speed};
            let pins = pins?;
            Some(crate::drivers::Oled {
                reset: pins.reset,
                cs: Output::new(pins.cs, Level::High, Speed::Low),
                dc: Output::new(pins.dc, Level::Low, Speed::Low),
                spi: embassy_stm32::spi::Spi::new_txonly(
                    pins.spi,
                    pins.sck,
                    pins.mosi,
                    pins.dma,
                    DisplayIrq,
                    display_config(),
                ),
                registers: pac::$spi,
                setup_cycles: DISPLAY_TIMING.setup_cycles,
                hold_cycles: DISPLAY_TIMING.hold_cycles,
            })
        }
    };
}
pub(crate) use display_binding;

macro_rules! bind_board {
    (
     tach: $tach:ident = $fg_mask:literal, contact: $contact:ident = $contact_mask:literal,
     key: $key:ident = $key_mask:literal $(, lid: $lid:ident = $lid_mask:literal)?;
     display: [$($dma:ident, $dma_irq:ident)?];
     gate: $trigger:ident;
     priorities: $input_irq:ident, $dispatch_irq:ident, $executor_irq:ident;
     identity $identity:tt
     motor: $timer:ident, $pwm:ident, $channel:tt, $polarity:ident, $edge:ident, $fan_slew:ident,
     $(
         spi {
             $spi:ident (sck: $sck:ident, mosi: $mosi:ident) pads $pads:ident;
             display $panel:ident { cs: $cs:ident active_low, dc: $dc:ident command_low, reset: $display_reset:ident active_low, geometry: ($width:literal, $height:literal), sequence: $sequence:ident, reset_ms: ($reset_low:literal, $settle:literal) } $(pulls { cs: $pull_cs:ident, sck: $pull_sck:ident })?
             transfer DmaTx
         }
     )?
     serial {
         $(@reserved $diag:ident (tx: $dtx:ident, rx: $drx:ident) diagnostic $idle:ident,)?
         $uart:ident (tx: $radio_tx:ident, rx: $radio_rx:ident) radio pads $radio_pads:ident,
         $pm:ident (tx: $pm_tx:ident, rx: $pm_rx:ident) particle_sensor pads $pm_pads:ident {
             control: $sensor:ident initial $sensor_start:ident $sensor_order:ident $operation:ident $(minimum_low_ms $minimum:literal)?,
             $(auxiliary: $sensor_aux:ident initial $aux_start:ident,)?
         },
         $($gestures:ident (tx: $gestures_tx:ident, rx: $gestures_rx:ident) $gesture_device:ident pads $gesture_pads:ident,)?
     }
     i2c {
         $($controller:ident (scl: $scl:ident, sda: $sda:ident) $mode:ident slew $slew:ident internal_pullups $pullups:literal [
             $($device:ident at $address:literal $({
                 $(reset: $rfid_reset:ident initial $rfid_start:ident probe $rfid_probe:ident $reset_order:ident)?
                 $(interrupt: $touch_key:ident $sense:ident no_pull)?
                 $(conversion: $conversion:ident)?
             })?),+ $(,)?
         ]),+ $(,)?
     }
     indicators {
            $((carrier_hz: $led_rate:literal, resolution: $led_resolution:ident($led_steps:literal), duty: $led_duty:ident) {
                $($led_timer:ident { $($led_role:ident : $led_pad:ident channel $led_channel:literal,)+ })+
            })+
        }
        buzzer: $tone_timer:ident, $tone_pin:ident, $tone_channel:literal, $circuit:ident,
        levels: $door_level:ident $(, $lid_level:ident)?; pull $pull:ident, rail [$($rail_level:ident)?],
        key_line: [$($key_line:ident, $key_pull:ident, $secondpull:ident $(, $thirdpull:ident)?)?],
        deadline: $deadline:ident, timebase: $timebase:ident,
        motor_executor: $executor:ident, motor_tick: $tick:ident,
        controlled { $($role:ident: $pad:ident => $signal:ident,)* }
        reserved {
            debug: [$($debug:ident),*],
            handoff: [$($handoff:ident)?], high: [$($held:ident),*],
            pulled: [$($pulled:ident)?], untouched: [$($untouched:ident),*]
        }
        inputs_and_outputs { $($name:ident: $pin:ident,)+ }
    ) => {
        use embassy_stm32::{Peri, interrupt, pac, peripherals};
        use embassy_stm32::interrupt::{Priority, typelevel::Interrupt as _};

        #[cfg(dedicated_touch)]
        pub use crate::resources::keys::DedicatedTouch as KeyInputs;
        #[cfg(not(dedicated_touch))]
        pub use crate::resources::keys::Scanned as KeyInputs;

        pub(crate) const CONTACT_PULL: embassy_stm32::gpio::Pull = embassy_stm32::gpio::Pull::$pull;
        pub(crate) const KEY_PULL: embassy_stm32::gpio::Pull = match &[$(embassy_stm32::gpio::Pull::$key_pull)?] as &[embassy_stm32::gpio::Pull] {
            [pull] => *pull, _ => embassy_stm32::gpio::Pull::None,
        };
        $(pub(crate) const SECONDARY_PULL: embassy_stm32::gpio::Pull = embassy_stm32::gpio::Pull::$secondpull;
          $(pub(crate) const TERTIARY_PULL: embassy_stm32::gpio::Pull = embassy_stm32::gpio::Pull::$thirdpull;)?)?
        $(pub(crate) const RAIL_START: embassy_stm32::gpio::Level = embassy_stm32::gpio::Level::$rail_level;)?
        pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::$fan_slew;
        pub(crate) const FAN_ACTIVE_LOW: bool = super::ACTIVE_TARGET.product().board.schematic().unwrap().motor_active_low;
        pub(crate) const FEEDBACK: purifier_profiles::motor::Edge = super::ACTIVE_TARGET.product().board.schematic().unwrap().feedback;
        #[cfg(stm32f4)]
        pub(crate) const BUZZER_AF: u8 = super::RESOURCES.buffered().unwrap().buzzer.af;
        #[cfg(fixed_buzzer_gate)]
        pub(crate) use peripherals::{$tone_pin as BuzzerPin, $tone_timer as BuzzerTimer};
        $(pub(crate) const $signal: super::idle::ActiveHigh =
            super::idle::ActiveHigh(processors::resources::gpio(stringify!($pad)));)*
        pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>;
            <[&str]>::len(&[
                $(stringify!($dtx), stringify!($drx),)?
                #[cfg(not(fixed_buzzer_gate))] stringify!($tone_pin),
                $(stringify!($pad),)* $(stringify!($handoff),)? $(stringify!($held),)* $(stringify!($pulled),)?
            ])];
        pub(crate) const KEY_LINE: crate::KeyLine = super::ACTIVE_TARGET.product().board.schematic().unwrap().key_line;
        pub(crate) const KEY_EDGE: embassy_stm32::exti::TriggerEdge = if KEY_LINE.asserted(true) {
            embassy_stm32::exti::TriggerEdge::Rising
        } else {
            embassy_stm32::exti::TriggerEdge::Falling
        };

        embassy_stm32::bind_interrupts!(pub(crate) struct UartIrqs {
            $uart => embassy_stm32::usart::BufferedInterruptHandler<peripherals::$uart>;
            $pm => embassy_stm32::usart::BufferedInterruptHandler<peripherals::$pm>;
            $($gestures => embassy_stm32::usart::BufferedInterruptHandler<peripherals::$gestures>;)?
        });

        super::pinout::display_binding!($($spi, $sck, $mosi, $cs, $dc, $display_reset, $dma, $dma_irq)?);

        pub(crate) use interrupt::$deadline as DEADLINE_IRQ;
        pub(crate) use interrupt::$executor as EXECUTOR_IRQ;
        pub(crate) use interrupt::$tick as MOTOR_TICK_IRQ;
        pub(crate) use pac::$deadline as DEADLINE_TIMER;
        pub(crate) use peripherals::$deadline as DeadlineTimer;
        #[cfg(any(not(stm32f4), update_receiver = "application"))]
        pub(crate) use pac::$timebase as TIMEBASE;
        #[cfg(update_receiver = "application")]
        pub(crate) use pac::$uart as RADIO_UART;

        pub(crate) fn prioritize_motor_interrupts() {
            use interrupt::typelevel as irq;
            irq::$deadline::set_priority(crate::drivers::critical::UNMASKED);
            irq::$uart::set_priority(Priority::$input_irq);
            irq::$pm::set_priority(Priority::$input_irq);
            $(irq::$gestures::set_priority(Priority::$input_irq);)?
            #[cfg(dedicated_touch)]
            <peripherals::$key as embassy_stm32::exti::Channel>::IRQ::set_priority(Priority::$input_irq);
            irq::$tick::set_priority(Priority::$dispatch_irq);
            irq::$executor::set_priority(Priority::$executor_irq);
        }

        #[interrupt]
        fn $deadline() {
            crate::drivers::deadline::on_deadline_interrupt();
        }

        #[interrupt]
        fn $tick() {
            crate::drivers::deadline::TICK.signal(());
        }

        #[interrupt]
        fn $executor() {
            crate::drivers::deadline::dispatch_motor();
        }

        pub(crate) fn freeze_supervisor_timers_on_halt() {
            #[cfg(stm32f4)]
            let freeze = pac::DBGMCU.apb1fzr();
            #[cfg(not(stm32f4))]
            let freeze = pac::DBGMCU.cr();
            freeze.modify(|w| {
                super::pinout::freeze_timer!(w, $timebase);
                super::pinout::freeze_timer!(w, $deadline);
                w.set_iwdg(true);
            });
        }


        pub(crate) const LINES: crate::drivers::contacts::Lines = crate::drivers::contacts::Lines {
            fg: $fg_mask, door: $contact_mask,
            key: $key_mask, lid: 0 $(| $lid_mask)?,
        };
        super::pinout::fan_route!($channel);
        pub(crate) const FAN_CHANNEL: usize = $channel - 1;
        pub(crate) const BUZZER_CHANNEL: usize = $tone_channel - 1;
        pub(crate) use pac::$tone_timer as BUZZER_TIMER;
        pub(crate) const FAN_TRIGGER: pac::timer::vals::Ts = pac::timer::vals::Ts::$trigger;
        pub(crate) use peripherals::$pwm as FanPin;
        pub(crate) const CLOCKS: bus_config::Clocks =
            super::ACTIVE_TARGET.product().board.clocks;
        pub(crate) use super::ACTIVE_MOTOR as MOTOR;
        pub(crate) use embassy_stm32::{
            pac::$timer as FAN_TIMER, peripherals::$timer as FanTimer,
        };

        pub(crate) fn fan_clocked() -> bool { super::pinout::enabled!($timer) }
        pub(crate) const SENSOR_START: embassy_stm32::gpio::Level =
            embassy_stm32::gpio::Level::$sensor_start;
        $(pub(crate) const SENSOR_AUX_START: embassy_stm32::gpio::Level =
            embassy_stm32::gpio::Level::$aux_start;)?
        type I2cPins = ($(
            (
                Peri<'static, peripherals::$controller>,
                Peri<'static, peripherals::$scl>,
                Peri<'static, peripherals::$sda>,
            ),
        )+);

        #[allow(non_snake_case)]
        pub(crate) fn configure_i2c(
            pins: I2cPins,
        ) -> [Option<(u8, crate::drivers::i2c::Configured)>; purifier_profiles::boards::BUFFERED_I2C_CAPACITY] {
            use crate::drivers::i2c;
            let ($(($controller, mut $scl, mut $sda),)+) = pins;
            // Construct the fixed ownership slots directly. Assigning into a
            // prefilled array would generate a drop path for a live HAL bus.
            macro_rules! ports {
                ($first:expr,) => { [Some($first), None] };
                ($first:expr, $second:expr,) => { [Some($first), Some($second)] };
            }
            ports!($({
                #[cfg(not(stm32f4))]
                const { assert!(!$pullups, "This GPIO cannot enable I2C internal pull-ups") };
                i2c::configure!(
                    ($controller, pac::$controller), $scl, $sda,
                    embassy_stm32::gpio::Speed::$slew, $pullups,
                )
            },)+)
        }

        crate::drivers::lights::bind_indicators! {
            $($($led_timer [$($led_role : $led_pad => $led_channel;)+])+)+
        }

        pub(crate) struct Pins {
            pub(crate) indicators: IndicatorPins,
            pub(crate) fan_pwm: Peri<'static, FanPin>,
            pub(crate) tach_irq: Peri<'static, peripherals::$tach>,
            pub(crate) contact_irq: Peri<'static, peripherals::$contact>,
            pub(crate) key_irq: Peri<'static, peripherals::$key>,
            $(pub(crate) lid_irq: Peri<'static, peripherals::$lid>,)?
            pub(crate) fan_timer: Peri<'static, FanTimer>,
            pub(crate) deadline: Peri<'static, DeadlineTimer>,
            pub(crate) pm: Peri<'static, peripherals::$pm>,
            $(pub(crate) gestures: Peri<'static, peripherals::$gestures>,)?
            pub(crate) display: DisplayPins,
            pub(crate) miio: Peri<'static, peripherals::$uart>,
            #[cfg(fixed_buzzer_gate)]
            pub(crate) buzzer_timer: Peri<'static, peripherals::$tone_timer>,
            #[cfg(fixed_buzzer_gate)]
            pub(crate) buzzer: Peri<'static, peripherals::$tone_pin>,
            pub(crate) reserved: Reserved,
            pub(crate) i2c: I2cPins,
            pub(crate) miio_tx: Peri<'static, peripherals::$radio_tx>,
            pub(crate) miio_rx: Peri<'static, peripherals::$radio_rx>,
            pub(crate) pm_tx: Peri<'static, peripherals::$pm_tx>,
            pub(crate) pm_rx: Peri<'static, peripherals::$pm_rx>,
            pub(crate) sensor: Peri<'static, peripherals::$sensor>,
            $(pub(crate) sensor_aux: Peri<'static, peripherals::$sensor_aux>,)?
            $(
                pub(crate) gestures_tx: Peri<'static, peripherals::$gestures_tx>,
                pub(crate) gestures_rx: Peri<'static, peripherals::$gestures_rx>,
            )?
            pub(crate) reader_reset: Option<(
                Peri<'static, embassy_stm32::gpio::AnyPin>,
                embassy_stm32::gpio::Level,
            )>,
            $($($(
                $(pub(crate) key: Peri<'static, peripherals::$touch_key>,)?
            )?)+)+
            $(pub(crate) $name: Peri<'static, peripherals::$pin>,)+
        }

        // Resolve pad identities before the HAL takes ownership. Reapply the
        // board's electrical overrides only after the peripherals are enabled.
        pub(crate) fn pad_setup(p: &mut Pins) -> impl FnOnce(bool) + use<> {
            use crate::drivers::io::{pin, SerialPads};
            let radio = (pin(&mut p.miio_tx), pin(&mut p.miio_rx));
            let particles = (pin(&mut p.pm_tx), pin(&mut p.pm_rx));
            $(let gestures = (
                pin::<peripherals::$gestures_tx>(&mut p.gestures_tx),
                pin::<peripherals::$gestures_rx>(&mut p.gestures_rx),
            );)?
            let _display_pulls = || {};
            $($(
                let _display_pulls = {
                    use embassy_stm32::pac::gpio::vals::Pupdr;
                    let pulls = [(pin(&mut p.display.3), Pupdr::$pull_cs),
                                 (pin(&mut p.display.1), Pupdr::$pull_sck)];
                    move || {
                        for ((port, n), pull) in pulls {
                            port.pupdr().modify(|w| w.set_pupdr(n, pull));
                        }
                    }
                };
            )?)?
            move |display_active| {
                SerialPads::$radio_pads.apply(radio.0, radio.1);
                SerialPads::$pm_pads.apply(particles.0, particles.1);
                $(SerialPads::$gesture_pads.apply(gestures.0, gestures.1);)?
                if display_active { _display_pulls(); }
                #[cfg(not(stm32f4))]
                crate::drivers::io::restore_swd();
            }
        }

        pub(crate) fn pins(p: embassy_stm32::Peripherals) -> Pins {
            // A fixed gate connects its pad only after the timer is silent.
            let tone = p.$tone_pin;
            $(
                #[cfg(stm32f4)]
                let (diagnostic_tx, diagnostic_rx) = super::idle::$idle::<peripherals::$diag>(p.$dtx, p.$drx);
                #[cfg(not(stm32f4))]
                let (diagnostic_tx, diagnostic_rx) = super::idle::$idle::<peripherals::$diag, _>(p.$dtx, p.$drx);
            )?
            Pins {
                indicators: ($($(( p.$led_timer, $(p.$led_pad,)+ ),)+)+),
                #[cfg(fixed_buzzer_gate)]
                buzzer_timer: p.$tone_timer,
                #[cfg(fixed_buzzer_gate)]
                buzzer: tone,
                reserved: [
                    $({ let _ = stringify!($diag); diagnostic_tx }, diagnostic_rx,)?
                    #[cfg(not(fixed_buzzer_gate))]
                    super::idle::tone(tone),
                    $(super::idle::latch(p.$handoff, embassy_stm32::gpio::Level::High),)?
                    $(super::idle::latch(p.$held, embassy_stm32::gpio::Level::High),)*
                    $(super::idle::latch_pulled_high(p.$pulled),)?
                    $(super::idle::latch(p.$pad, embassy_stm32::gpio::Level::Low),)*
                ],
                fan_pwm: p.$pwm,
                tach_irq: p.$tach,
                contact_irq: p.$contact,
                key_irq: p.$key,
                $(lid_irq: p.$lid,)?
                fan_timer: p.$timer,
                deadline: p.$deadline,
                pm: p.$pm,
                $(gestures: p.$gestures,)?
                display: ($(p.$spi, p.$sck, p.$mosi, p.$cs, p.$dc, p.$display_reset, p.$dma,)?),
                miio: p.$uart,
                i2c: ($((p.$controller, p.$scl, p.$sda),)+),
                miio_tx: p.$radio_tx,
                miio_rx: p.$radio_rx,
                pm_tx: p.$pm_tx,
                pm_rx: p.$pm_rx,
                sensor: p.$sensor,
                $(sensor_aux: p.$sensor_aux,)?
                $(gestures_tx: p.$gestures_tx, gestures_rx: p.$gestures_rx,)?
                reader_reset: [
                    $($($($(
                        (p.$rfid_reset.into(), embassy_stm32::gpio::Level::$rfid_start),
                    )?)?)+)+
                ].into_iter().next(),
                $($($(
                    $(key: p.$touch_key,)?
                )?)+)+
                $($name: p.$pin,)+
            }
        }
    };
}
pub(crate) use bind_board;
