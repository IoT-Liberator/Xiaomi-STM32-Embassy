//! Project the schematic into bus attachments, GPIO ownership and requirements.
//! The corresponding typed adapter consumes the same declaration in
//! purifier-boards/src/board/pinout.rs.
#[allow(unused_macros)]
macro_rules! board_catalogue {
    ($($item:item)*) => { $($item)* };
}

#[allow(unused_macros)]
macro_rules! bind_schematic {
    (
        motor: $timer:ident, $pwm:ident, $channel:tt, $polarity:ident, $edge:ident, $fan_slew:ident, $start_hz:literal,
        $(
            spi {
                $spi:ident (sck: $sck:ident, mosi: $mosi:ident) pads $pads:path;
                display $panel:ident { cs: $cs:ident active_low, dc: $dc:ident command_low, reset: $display_reset:ident active_low, geometry: ($width:literal, $height:literal), sequence: $sequence:ident, reset_ms: ($reset_low:literal, $settle:literal) } $(pulls { cs: $pull_cs:ident, sck: $pull_sck:ident })?
                transfer DmaTx
            }
        )?
        serial {
            $(@reserved $diag:ident (tx: $dtx:ident, rx: $drx:ident) diagnostic $idle:ident,)?
            $uart:ident (tx: $radio_tx:ident, rx: $radio_rx:ident) radio pads $radio_pads:ident,
            $pm:ident (tx: $pm_tx:ident, rx: $pm_rx:ident) particle_sensor pads $pm_pads:ident {
                control: $sensor:ident initial $sensor_start:ident $sensor_order:ident,
                $(auxiliary: $sensor_aux:ident initial $aux_start:ident,)?
            },
            $($gestures:ident (tx: $gestures_tx:ident, rx: $gestures_rx:ident) $gesture_device:ident pads $gesture_pads:ident,)?
        }
        i2c {
            $($controller:ident (scl: $scl:ident, sda: $sda:ident) $mode:ident slew $slew:ident internal_pullups $pullups:literal [
                $($device:ident at $address:literal $({
                    $(reset: $rfid_reset:ident initial $rfid_start:ident probe $rfid_probe:ident $reset_order:ident)?
                    $(interrupt: $touch_key:ident)?
                    $(conversion: $conversion:ident)?
                })?),+ $(,)?
            ]),+ $(,)?
        }
        indicators {
            $($led_timer:ident (carrier_hz: $led_rate:literal, resolution: $led_resolution:ident($led_steps:literal), duty: $led_duty:ident)
                [$($led_role:ident : $led_pad:ident => $led_channel:literal, $led_state:ident $($led_lamp:literal)?;)+]
            )+
        }
        buzzer: $tone_timer:ident, $tone_pin:ident, $tone_channel:literal, $circuit:ident,
        levels: $door_level:ident $(, $lid_level:ident)?; pull $pull:ident, rail [$($rail_level:ident)?],
        key_line: $key_line:ident, pull $key_pull:ident,
        deadline: $deadline:ident, timebase: $timebase:ident,
        motor_executor: $executor:ident, motor_tick: $tick:ident, buffer: $buf:literal,
        controlled { $($role:ident: $pad:ident => $signal:ident,)* }
        reserved {
            debug: [$($swdio:ident, $swclk:ident $(, $swo:ident)?)?],
            handoff: [$($handoff:ident)?], high: [$($held:ident),*],
            pulled: [$($pulled:ident)?], untouched: [$($untouched:ident),*]
        }
        inputs_and_outputs { $($name:ident: $pin:ident,)+ }
    ) => {
        pub(super) mod routes {
            const fn instance(peripheral: &str) -> u8 {
                let digits = match peripheral.as_bytes() {
                    [b'T', b'I', b'M', rest @ ..]
                    | [b'S', b'P', b'I', rest @ ..]
                    | [b'I', b'2', b'C', rest @ ..]
                    | [b'U', b'A', b'R', b'T', rest @ ..]
                    | [b'U', b'S', b'A', b'R', b'T', rest @ ..] => rest,
                    _ => panic!("unsupported peripheral in the HAL wiring declaration"),
                };
                match digits {
                    [digit @ b'1'..=b'9'] => *digit - b'0',
                    [tens @ b'1'..=b'9', units @ b'0'..=b'9'] => 10 * (*tens - b'0') + (*units - b'0'),
                    _ => panic!("wiring peripheral identifier must end in an instance from 1 to 99"),
                }
            }

            const _: () = assert!(instance("TIM12") == 12);
            pub const SCHEMATIC: super::super::Schematic = super::super::Schematic {
                components: HAL,
                definition: file!(),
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
                    instance: instance(stringify!($controller)),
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
                initial_hz: $start_hz,
                slew: stringify!($fan_slew),
                deadline: instance(stringify!($deadline)),
                timebase: instance(stringify!($timebase)),
                dispatch: super::super::vector(stringify!($tick)),
                executor: super::super::vector(stringify!($executor)),
                radio_buffer: $buf,
                tone: processors::resources::TimerChannel {timer: instance(stringify!($tone_timer)), channel: $tone_channel},
                contact_pull: stringify!($pull),
                key_pull: stringify!($key_pull),
                handoff_high: <[&str]>::first(&[$(stringify!($handoff))?]).copied(),
                hold_high: &[$(stringify!($held)),*],
                pulled_high: <[&str]>::first(&[$(stringify!($pulled))?]).copied(),
                untouched: &[$(stringify!($untouched)),*],
                diagnostic_instance: <[u8]>::first(&[$(instance(stringify!($diag)))?]).copied(),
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
                key_line: super::super::KeyLine::$key_line,
                touch_irq: super::super::KeyLine::$key_line.rearm_after_read(),
                gestures: <[u8]>::first(&[$(instance(stringify!($gestures)))?]).copied(),
            };

            const RADIO: u8 = instance(stringify!($uart));
            const PARTICLES: u8 = instance(stringify!($pm));
            $(const GESTURES: u8 = instance(stringify!($gestures));)?
            pub const INDICATORS: &[super::super::indicators::Bank] =
                super::super::indicators::banks!(
                    $($led_timer (carrier_hz: $led_rate, resolution: $led_resolution($led_steps), duty: $led_duty)
                        [$($led_role : $led_pad => $led_channel, $led_state $($led_lamp)?;)+]
                    )+
                );
            pub const CONTACTS: super::super::Contacts = super::super::Contacts {
                door: super::super::OpenLevel::$door_level,
                lid: <[super::super::OpenLevel]>::first(&[$(super::super::OpenLevel::$lid_level)?]).copied(),
            };
            pub const BUZZER: super::super::Buzzer = super::super::Buzzer::$circuit;
            pub const STAGES: super::super::Stages = super::super::stages(&[$(stringify!($role)),*]);
            pub const MOTOR_TIMER: u8 = instance(stringify!($timer));
            pub const BUSES: bus_config::Buses = bus_config::Buses {
                spi: <[bus_config::SpiPort]>::first(&[$(
                    bus_config::SpiPort::new(
                        instance(stringify!($spi)),
                        crate::devices::$panel,
                        $pads,
                    ),
                )?]).copied(),
                serial: &[
                    bus_config::UartPort::new(RADIO, crate::devices::RADIO),
                    bus_config::UartPort::new(PARTICLES, crate::devices::PARTICLES),
                    $(bus_config::UartPort::new(GESTURES, crate::devices::$gesture_device),)?
                ],
                i2c: &[
                    $(bus_config::I2cBus::$mode(
                        instance(stringify!($controller)),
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

            const MOTOR_RAIL: bool = has_role(&[$(stringify!($name)),+], b"rail");
            const MOTOR_RELEASE: bool = has_role(&[$(stringify!($name)),+], b"release");
            const _: () = assert!(!MOTOR_RELEASE || MOTOR_RAIL, "motor release requires a supply rail");
            const _: () = assert!(
                !MOTOR_RAIL || MOTOR_RELEASE || LID_PIN,
                "latched motor supply requires a grille contact",
            );

            pub const HAL: super::super::HalRoutes = super::super::HalRoutes {
                measurement: <[crate::sensors::Sht4xConversion]>::first(&[
                    $($($($({
                        assert!(crate::devices::$device.role.matches(crate::devices::SHT4X.role),
                            "only an SHT4x attachment selects a single-shot conversion");
                        crate::sensors::Sht4xConversion::$conversion
                    },)?)?)+)+
                ]).copied(),
                motor_supply: if MOTOR_RELEASE {
                    super::super::MotorSupply::Sequenced
                } else if MOTOR_RAIL {
                    super::super::MotorSupply::Latched
                } else {
                    super::super::MotorSupply::Unswitched
                },
                reader_probe: <[crate::sensors::RfidProbe]>::first(&[
                    $($($($(crate::sensors::RfidProbe::$rfid_probe,)?)?)+)+
                ]).copied(),
                display: <[u8]>::first(&[$(instance(stringify!($spi)))?]).copied(),
                lid: LID_PIN,
                gpio: key_gpio_count(&[$(stringify!($name)),+])
                    + (!ATTACHED_KEY.is_empty()) as u8,
                rear: has_role(&[$(stringify!($name)),+], b"rear_button"),
                touch_irq: super::super::KeyLine::$key_line.rearm_after_read(),
                shared_touch_reader: matches!(super::super::KeyLine::$key_line, super::super::KeyLine::SharedFalling),
                i2c: &[$(instance(stringify!($controller))),+],
                gestures: <[u8]>::first(&[$(instance(stringify!($gestures)))?]).copied(),
            };
        }
    };
}
