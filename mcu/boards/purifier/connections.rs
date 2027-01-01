//! Project the schematic into bus attachments, GPIO ownership and requirements.
//! The corresponding typed adapter consumes the same declaration in
//! purifier-boards/src/board/pinout.rs.
#[allow(unused_macros)]
macro_rules! oscillator {
    (InferredCrystal($mhz:literal)) => {
        Oscillator::Crystal($mhz * MEGAHERTZ)
    };
    (Internal) => {
        Oscillator::Internal
    };
}

#[allow(unused_macros)]
macro_rules! apply_rtc {
    (Enabled, $clocks:ident) => {
        $clocks.with_rtc()
    };
    (Disabled, $clocks:ident) => {
        $clocks
    };
}

#[allow(unused_macros)]
macro_rules! particle_control {
    (recovery_only minimum_low_ms $ms:literal) => {
        ParticleControl::RecoveryOnly {
            minimum_low_ms: $ms,
        }
    };
    (scheduled_high minimum_low_ms $ms:literal) => {
        ParticleControl::Scheduled {
            minimum_low_ms: Some($ms),
        }
    };
    (scheduled_high) => {
        ParticleControl::Scheduled {
            minimum_low_ms: None,
        }
    };
}

#[allow(unused_macros)]
macro_rules! bind_schematic {
    (
        identity {
            $(#[$doc:meta])* pub const $symbol:ident;
            $key:literal, $id:literal, $revision:ident $(($rev:literal))?,
            $family:ident::$chip:ident, $marking:ident $(($part:literal))?,
            $source:ident $(($mhz:literal))?, $frequency:literal, $rtc:ident, $reset:ident, $retention:ident
        }
        motor: $timer:ident, $pwm:ident, $channel:tt, $polarity:ident, $edge:ident, $fan_slew:ident,
        $(
            spi {
                $spi:ident (sck: $sck:ident, mosi: $mosi:ident) pads $pads:ident;
                display $panel:ident { cs: $cs:ident active_low initial High, dc: $dc:ident command_low initial Low, reset: $display_reset:ident active_low initial Low, geometry: ($width:literal, $height:literal), sequence: $sequence:ident, reset_ms: ($reset_low:literal, $settle:literal), } $(pulls { cs: $pull_cs:ident, sck: $pull_sck:ident })?
                transfer DmaTx
            }
        )?
        serial {
            $(@reserved $diag:ident (tx: $dtx:ident, rx: $drx:ident) diagnostic $idle:ident,)?
            $uart:ident (tx: $radio_tx:ident, rx: $radio_rx:ident) radio pads $radio_pads:ident,
            $pm:ident (tx: $pm_tx:ident, rx: $pm_rx:ident) particle_sensor pads $pm_pads:ident {
                control: $sensor:ident initial $sensor_start:ident $sensor_order:ident $operation:ident $(minimum_low_ms $minimum:literal)?,
                $(auxiliary: $sensor_aux:ident hold $aux_start:ident,)?
            },
            $($gestures:ident (tx: $gestures_tx:ident, rx: $gestures_rx:ident) $gesture_device:ident pads $gesture_pads:ident,)?
        }
        i2c {
            $($controller:ident (scl: $scl:ident, sda: $sda:ident) $mode:ident slew $slew:ident internal_pullups $pullups:literal [
                $($device:ident at $address:literal $({
                    $(reset: $rfid_reset:ident initial $rfid_start:ident probe $rfid_probe:ident $reset_order:ident)?
                    $(interrupt: $touch_key:ident $sense:ident no_pull)?
                    $(wait: $wait:ident, all_ones: $all_ones:ident)?
                })?),+ $(,)?
            ]),+ $(,)?
        }
        indicators {
            $((carrier_hz: $led_rate:literal, resolution: $led_resolution:ident($led_steps:literal), duty: $led_duty:ident) {
                $($led_timer:ident { $($led_role:ident : $led_pad:ident channel $led_channel:literal,)+ })+
            })+
        }
        buzzer: $tone_timer:ident, $tone_pin:ident, $tone_channel:literal, $circuit:ident,
        levels: $door_level:ident $(, $lid_level:ident)?; pull $pull:ident, rail [$($rail_level:ident $supply:ident)?],
        initial { $(($output:ident, $initial:ident),)* }
        key_line: [$($key_line:ident, $key_pull:ident, $secondpull:ident $(, $thirdpull:ident)?)?],
        deadline: $deadline:ident, timebase: $timebase:ident,
        motor_executor: $executor:ident, motor_tick: $tick:ident,
        controlled { $($role:ident: $pad:ident => $signal:ident,)* }
        reserved {
            debug: [$($swdio:ident, $swclk:ident $(, $swo:ident)?)?],
            handoff: [$($handoff:ident)?], high: [$($held:ident),*],
            pulled: [$($pulled:ident)?], untouched: [$($untouched:ident),*]
        }
        inputs_and_outputs { $($name:ident: $pin:ident,)+ }
    ) => {
        $(#[$doc])*
        pub const $symbol: super::Board = {
            use super::*;
            use processors::$family::$chip as CHIP;
            let source = oscillator!($source $(($mhz))?);
            let base_clocks = CHIP.clocks.resolve(source, $frequency * MEGAHERTZ);
            Board {
                key: $key, id: $id,
                revision: Evidence::$revision $(($rev))?,
                marking: Evidence::$marking $(($part))?,
                routing: Routing::Hal(crate::Hardware::$symbol, &routes::SCHEMATIC),
                contacts: routes::CONTACTS,
                buzzer: routes::BUZZER,
                stages: routes::STAGES,
                indicators: routes::INDICATORS,
                motor_timer: routes::MOTOR_TIMER,
                processor: &CHIP,
                clocks: apply_rtc!($rtc, base_clocks),
                buses: routes::BUSES,
                reservations: Reservations::NONE.with_retention(crate::memory::Retention::$retention),
                reset: ResetCircuit::$reset,
                particle_control: particle_control!($operation $(minimum_low_ms $minimum)?),
            }
        };
        mod routes {
            use processors::resources::{timer_instance, i2c_instance, uart_instance};

            pub const SCHEMATIC: super::super::Schematic = super::super::Schematic {
                components: HAL,
                definition: file!(),
                initial_levels: &[
                    $((stringify!($output), stringify!($initial)),)*
                    $((stringify!($pad), "Low"),)*
                    $((stringify!($cs), "High"), (stringify!($dc), "Low"), (stringify!($display_reset), "Low"),)?
                    (stringify!($sensor), stringify!($sensor_start)),
                    $((stringify!($sensor_aux), stringify!($aux_start)),)?
                    $($($($((stringify!($rfid_reset), stringify!($rfid_start)),)?)?)+)+
                ],
                sensor_after_i2c: matches!(super::super::SensorStart::$sensor_order, super::super::SensorStart::AfterI2c),
                reader_before_display: matches!(<[super::super::ReaderStart]>::first(&[
                    $($($($(super::super::ReaderStart::$reset_order,)?)?)+)+
                ]), Some(super::super::ReaderStart::BeforeDisplay)),
                diagnostic_style: <[&str]>::first(&[$(stringify!($idle))?]).copied(),
                diagnostic: <[&str]>::first(&[$(stringify!($diag))?]).copied(),
                radio: RADIO,
                particles: PARTICLES,
                fan: stringify!($pwm),
                buzzer: stringify!($tone_pin),
                i2c: &[$(super::super::I2cConnection {
                    instance: i2c_instance(stringify!($controller)),
                    scl: stringify!($scl),
                    sda: stringify!($sda),
                    mode: stringify!($mode),
                    slew: stringify!($slew),
                    internal_pullups: $pullups,
                    controls: &[$($(
                        $(super::super::I2cSignal {
                            address: $address,
                            signal: "reset",
                            pin: stringify!($rfid_reset),
                        },)?
                        $(super::super::I2cSignal {
                            address: $address,
                            signal: "IRQ",
                            pin: stringify!($touch_key),
                        },)?
                    )?)+],
                }),+],
                serial: &[
                    super::super::UartConnection {
                        instance: RADIO,
                        controller: stringify!($uart),
                        pads: stringify!($radio_pads),
                        tx: stringify!($radio_tx),
                        rx: stringify!($radio_rx),
                        control: &[],
                    },
                    super::super::UartConnection {
                        instance: PARTICLES,
                        controller: stringify!($pm),
                        pads: stringify!($pm_pads),
                        tx: stringify!($pm_tx),
                        rx: stringify!($pm_rx),
                        control: &[
                            ("control", stringify!($sensor)),
                            $(("auxiliary", stringify!($sensor_aux)),)?
                        ],
                    },
                    $(super::super::UartConnection {
                        instance: GESTURES,
                        controller: stringify!($gestures),
                        pads: stringify!($gesture_pads),
                        tx: stringify!($gestures_tx),
                        rx: stringify!($gestures_rx),
                        control: &[],
                    },)?
                ],
                display_pulls: <[(&str, &str)]>::first(&[$($((stringify!($pull_cs), stringify!($pull_sck)))?)?]).copied(),
                display_geometry: <[(u16, u16)]>::first(&[$(($width, $height))?]).copied(),
                display_startup: <[super::super::display::DisplayStartup]>::first(&[$(
                    super::super::display::DisplayStartup {
                        sequence: super::super::display::sequence!($panel, $sequence),
                        reset_ms: ($reset_low, $settle),
                    }
                )?]).copied(),
                motor_output: processors::resources::TimerChannel {timer: MOTOR_TIMER, channel: $channel},
                motor_active_low: matches!(super::super::Polarity::$polarity, super::super::Polarity::ActiveLow),
                feedback: crate::motor::Edge::$edge,
                slew: stringify!($fan_slew),
                deadline: timer_instance(stringify!($deadline)),
                timebase: timer_instance(stringify!($timebase)),
                dispatch: super::super::vector(stringify!($tick)),
                executor: super::super::vector(stringify!($executor)),
                tone: processors::resources::TimerChannel {timer: timer_instance(stringify!($tone_timer)), channel: $tone_channel},
                door_pull: stringify!($pull),
                auxiliary_pulls: &[$(stringify!($secondpull), $(stringify!($thirdpull),)?)?],
                key_pull: match &[$(stringify!($key_pull))?] as &[&str] { [pull] => pull, _ => "None" },
                handoff_high: <[&str]>::first(&[$(stringify!($handoff))?]).copied(),
                hold_high: &[$(stringify!($held)),*],
                pulled_high: <[&str]>::first(&[$(stringify!($pulled))?]).copied(),
                untouched: &[$(stringify!($untouched)),*],
                diagnostic_instance: <[u8]>::first(&[$(uart_instance(stringify!($diag)))?]).copied(),
                pins: &[
                    $(("diagnostic_tx", stringify!($dtx)), ("diagnostic_rx", stringify!($drx)),)?
                    $(
                        ("oled_sck", stringify!($sck)),
                        ("oled_mosi", stringify!($mosi)),
                        ("oled_cs", stringify!($cs)),
                        ("oled_dc", stringify!($dc)),
                        ("oled_rst", stringify!($display_reset)),
                    )?
                    $($($(
                        $(("rfid_rst", stringify!($rfid_reset)),)?
                        $(("key", stringify!($touch_key)),)?
                    )?)+)+

                    $((stringify!($name), stringify!($pin))),+
                ],
                reserved_pads: &[
                    $(
                        ("SWDIO", stringify!($swdio)), ("SWCLK", stringify!($swclk)),
                        $(("SWO", stringify!($swo)),)?
                    )?
                    $((stringify!($role), stringify!($pad))),*
                ],
                key_line: KEY_LINE,
                touch_irq: KEY_LINE.rearm_after_read(),
                gestures: <[u8]>::first(&[$(uart_instance(stringify!($gestures)))?]).copied(),
            };

            const RADIO: u8 = uart_instance(stringify!($uart));
            const PARTICLES: u8 = uart_instance(stringify!($pm));
            $(const GESTURES: u8 = uart_instance(stringify!($gestures));)?
            pub const INDICATORS: &[super::super::indicators::Bank] =
                &[$($(
                    super::super::indicators::Bank {
                        timer: timer_instance(stringify!($led_timer)),
                        carrier_hz: $led_rate,
                        resolution: processors::resources::PwmResolution::$led_resolution($led_steps),
                        duty: super::super::indicators::Duty::$led_duty,
                        outputs: &[$(super::super::indicators::Output {
                            role: stringify!($led_role),
                            pin: stringify!($led_pad),
                            channel: $led_channel,
                            lamp: super::super::indicators::lamp(stringify!($led_role)),
                        },)+],
                    },
                )+)+];
            pub const CONTACTS: super::super::Contacts = super::super::Contacts {
                door: super::super::OpenLevel::$door_level,
                lid: <[super::super::OpenLevel]>::first(&[$(super::super::OpenLevel::$lid_level)?]).copied(),
            };
            pub const BUZZER: super::super::Buzzer = super::super::Buzzer::$circuit;
            pub const STAGES: super::super::Stages = super::super::stages(&[$(stringify!($role)),*]);
            pub const MOTOR_TIMER: u8 = timer_instance(stringify!($timer));
            pub const BUSES: bus_config::Buses = bus_config::Buses {
                spi: <[bus_config::SpiPort]>::first(&[$(
                    bus_config::SpiPort::new(
                        processors::resources::spi_instance(stringify!($spi)),
                        crate::devices::$panel,
                        processors::$family::$pads,
                    ),
                )?]).copied(),
                serial: &[
                    bus_config::UartPort::new(RADIO, crate::devices::RADIO),
                    bus_config::UartPort::new(PARTICLES, crate::devices::PARTICLES),
                    $(bus_config::UartPort::new(GESTURES, crate::devices::$gesture_device),)?
                ],
                i2c: &[
                    $(bus_config::I2cBus::$mode(
                        i2c_instance(stringify!($controller)),
                        &[$(crate::devices::bind_i2c(crate::devices::$device, $address)),+],
                    )),+
                ],
            };
            const fn has_role(names: &[&str], role: &[u8]) -> bool {
                let mut i = 0;
                while i < names.len() {
                    if super::super::role_is(names[i], role) {
                        return true;
                    }
                    i += 1;
                }
                false
            }

            const fn key_gpio_count(names: &[&str]) -> u8 {
                has_role(names, b"key") as u8
                    + has_role(names, b"key2") as u8
                    + has_role(names, b"key3") as u8
            }

            const LID_PIN: bool = has_role(&[$(stringify!($name)),+], b"lid");

            const KEY_LINE: super::super::KeyLine = match &[
                $(super::super::KeyLine::$key_line,)?
                $($($($(match stringify!($sense).as_bytes() {
                    b"rising" => {
                        assert!(crate::devices::$device.role.matches(crate::devices::TOUCH.role),
                            "rising IRQ requires the dedicated touch controller");
                        super::super::KeyLine::DedicatedRising
                    }
                    b"falling" => {
                        assert!(crate::devices::$device.role.matches(crate::devices::CKS05T.role),
                            "falling IRQ requires the CKS05T controller");
                        super::super::KeyLine::SharedFalling
                    }
                    _ => panic!("unsupported touch interrupt edge"),
                },)?)?)+)+
            ] as &[super::super::KeyLine] {
                [line] => *line,
                _ => panic!("provide exactly one primary key or touch interrupt"),
            };

            const ATTACHED_KEY: &[&str] = &[
                $($($($(stringify!($touch_key),)?)?)+)+
            ];

            const READER_RESETS: &[&str] = &[
                $($($($({ let _pad = stringify!($rfid_reset); crate::devices::$device.role.key() },)?)?)+)+
            ];
            const _: () = match READER_RESETS {
                [] => (),
                [device] => assert!(
                    super::super::role_is(device, b"rfid"),
                    "only the RFID attachment can claim the reader reset",
                ),
                _ => panic!("one RFID reset can be claimed"),
            };

            const MOTOR_SUPPLY: super::super::MotorSupply = {
                use super::super::MotorSupply::*;
                let release = has_role(&[$(stringify!($name)),+], b"release");
                match (&[$(stringify!($supply).as_bytes())?] as &[&[u8]], release) {
                    ([], false) => Unswitched,
                    ([b"sequenced"], true) => Sequenced,
                    ([b"latched"], false) if LID_PIN => Latched,
                    ([b"latched"], false) => panic!("latched motor supply requires a grille contact"),
                    ([], true) => panic!("motor release requires a supply rail"),
                    _ => panic!("sequenced motor supply requires rail and release outputs"),
                }
            };

            pub const HAL: super::super::HalRoutes = super::super::HalRoutes {
                measurement: <[crate::sensors::Sht4xAcquisition]>::first(&[
                    $($($($({
                        assert!(crate::devices::$device.role.matches(crate::devices::SHT4X.role),
                            "only an SHT4x attachment selects a single-shot conversion");
                        crate::sensors::Sht4xAcquisition {
                            wait: drv_sht4x::Wait::$wait,
                            all_ones: drv_sht4x::AllOnes::$all_ones,
                        }
                    },)?)?)+)+
                ]).copied(),
                motor_supply: MOTOR_SUPPLY,
                reader_probe: <[crate::sensors::RfidProbe]>::first(&[
                    $($($($(crate::sensors::RfidProbe::$rfid_probe,)?)?)+)+
                ]).copied(),
                display: <[u8]>::first(&[$(processors::resources::spi_instance(stringify!($spi)))?]).copied(),
                lid: LID_PIN,
                gpio: key_gpio_count(&[$(stringify!($name)),+])
                    + (!ATTACHED_KEY.is_empty()) as u8,
                rear: has_role(&[$(stringify!($name)),+], b"rear_button"),
                touch_irq: KEY_LINE.rearm_after_read(),
                shared_touch_reader: matches!(KEY_LINE, super::super::KeyLine::SharedFalling),
                i2c: &[$(i2c_instance(stringify!($controller))),+],
                gestures: <[u8]>::first(&[$(uart_instance(stringify!($gestures)))?]).copied(),
            };
        }
    };
}
