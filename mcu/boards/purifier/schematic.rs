// Group physical connections once. The catalogue consumes values, the HAL
// consumes type names. Both see the same roles and the same optional pads.
#[allow(unused_macros)]
macro_rules! pinout {
    (
        motor {
            drive: $drive:ident on $timer:ident channel $channel:tt $polarity:ident slew $speed:ident start_hz $initial:literal,
            feedback: $tach:ident $edge:ident no_pull,
            $(rail: $rail:ident initial $start:ident,)?
            $(release: $release:ident initial High,)?
            cutoff: hardware_gate on $deadline:ident,
        }
        $(spi $spi:tt)?
        serial $serial:tt
        i2c $i2c:tt
        interlocks {
            door: $door:ident open $door_level:ident pull $pull:ident,
            $(lid: $cover:ident open $lid_level:ident pull Up,)?
        }
        buttons {
            primary: $line:ident pull $keypull:ident,
            $(keys: [$first:ident, $second:ident active_low $(, $third:ident active_low)?],)?
            $(rear: $rear:ident active_low no_pull,)?
        }
        indicators initial Off $leds:tt
        buzzer {
            output: $tone:ident on $tone_timer:ident channel $tone_channel:literal $circuit:ident initial Silent,
            $(enable: $enable:ident initial Low,)?
            $(strike: $strike:ident active_high initial Low,)?
        }
        $(treatment {
            $(ionizer: $ion:ident active_high initial Low,)?
            $(plasma: $plasma:ident active_high initial Low, uv: $uv:ident active_high initial Low,)?
        })?
        reserved {
            $(debug: { swdio: $swdio:ident, swclk: $swclk:ident $(, swo: $swo:ident)? },)?
            $(handoff: reset_peripherals_holding_high $handoff:ident,)?
            $(hold_high: [$($held:ident),+],)?
            $(pull_and_hold_high: $pulled:ident,)?
            $(hold_high_after_inputs: $idle:ident,)?
            $(leave_unconfigured: [$($unconfigured:ident),+],)?
        }
        execution {
            timebase: $timebase:ident,
            software_vectors: { dispatch: $tick:ident, executor: $executor:ident },
            radio_buffer_bytes: $buf:literal,
        }
    ) => {
        bind_schematic! {
            motor: $timer, $drive, $channel, $polarity, $edge, $speed, $initial,
            $(spi $spi)?
            serial $serial
            i2c $i2c
            indicators $leds
            buzzer: $tone_timer, $tone, $tone_channel, $circuit,
            levels: $door_level $(, $lid_level)?; pull $pull, rail [$($start)?],
            key_line: $line, pull $keypull,
            deadline: $deadline, timebase: $timebase,
            motor_executor: $executor, motor_tick: $tick, buffer: $buf,
            controlled {
                $(strike: $strike => CHIME_STRIKE,)?
                $(
                    $(ionizer: $ion => IONIZER,)?
                    $(plasma: $plasma => PLASMA, uv: $uv => UV,)?
                )?
            }
            reserved {
                debug: [$($swdio, $swclk $(, $swo)?)?],
                handoff: [$($handoff)?], high: [$($($held),+)?],
                pulled: [$($pulled)?], untouched: [$($($unconfigured),+)?]
            }
            inputs_and_outputs {
                tach: $tach, contact: $door,
                $(lid: $cover,)? $(rail: $rail,)? $(release: $release,)?
                $(key: $first, key2: $second, $(key3: $third,)?)?
                $(rear_button: $rear,)? $(buzzer_enable: $enable,)? $(idle_high: $idle,)?
            }
        }
    };
}

// Named schematic operands project to the register adapter's existing types.
#[cfg_attr(not(full_catalogue), allow(unused_macros))]
macro_rules! segment_route {
    (uart $instance:literal { tx: $tx:expr, rx: $rx:expr, baud: $baud:expr }) => {
        UartPins::on($instance, $tx, $rx, $baud)
    };
    (i2c $routing:ident $instance:literal { scl: $scl:expr, sda: $sda:expr, devices: $devices:expr $(, conversion: $conversion:ident)? }) => {
        StandardI2c {
            $(measurement: Some(crate::sensors::Sht4xConversion::$conversion),)?
            ..StandardI2c::$routing($instance, $scl, $sda, $devices)
        }
    };
    (panel msb_first { clock: $clock:expr, data: $data:expr }) => {
        PanelBus::gpio_msb_first($clock, $data)
    };
    (panel lsb_first { clock: $clock:expr, data: $data:expr, strobe: $strobe:expr }) => {
        PanelBus::gpio_lsb_first($clock, $data, $strobe)
    };
    (waveform { pin: $pin:expr, timer: $timer:literal, channel: $channel:literal }) => {
        TimerOutput::active_high_idle_low($pin, $timer, $channel)
    };
}
