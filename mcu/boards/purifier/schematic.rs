// Group physical connections once. The catalogue consumes values, the HAL
// consumes type names. Both see the same roles and the same optional pads.
#[allow(unused_macros)]
macro_rules! connect {
    (
        $(#[$doc:meta])* pub const $symbol:ident;
        key: $key:literal, id: $id:literal, revision: $revision:ident $(($rev:literal))?,
        processor: $family:ident::$chip:ident {
            marking: $marking:ident $(($part:literal))?,
            oscillator: $source:ident $(($mhz:literal MHz))?, frequency: $frequency:literal MHz,
            rtc: $rtc:ident, reset: $reset:ident, retention: $retention:ident,
        }
        motor {
            drive: $drive:ident on $timer:ident channel $channel:tt $polarity:ident slew $speed:ident,
            feedback: $tach:ident $edge:ident no_pull,
            $(rail: $rail:ident initial $start:ident run High $supply:ident,)?
            $(release: $release:ident initial High run High interlock Low,)?
            cutoff: hardware_gate on $deadline:ident,
        }
        $(spi $spi:tt)?
        serial 8N1 idle High $serial:tt
        i2c $i2c:tt
        interlocks {
            door: $door:ident open $door_level:ident pull $pull:ident,
            $(lid: $cover:ident open $lid_level:ident pull Up,)?
        }
        buttons {
            $(primary: $first:ident $line:ident pull $keypull:ident,
              secondary: $second:ident ActiveLow pull $secondpull:ident,
              $(tertiary: $third:ident ActiveLow pull $thirdpull:ident,)?)?
            $(rear: $rear:ident ActiveLow pull None,)?
        }
        indicators ActiveHigh idle Low initial Off $leds:tt
        buzzer {
            output: $tone:ident on $tone_timer:ident channel $tone_channel:literal $circuit:ident ActiveHigh idle Low initial Silent,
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
        }
    ) => {
        bind_schematic! {
            identity {
                $(#[$doc])* pub const $symbol;
                $key, $id, $revision $(($rev))?,
                $family::$chip, $marking $(($part))?,
                $source $(($mhz))?, $frequency, $rtc, $reset, $retention
            }
            motor: $timer, $drive, $channel, $polarity, $edge, $speed,
            $(spi $spi)?
            serial $serial
            i2c $i2c
            indicators $leds
            buzzer: $tone_timer, $tone, $tone_channel, $circuit,
            levels: $door_level $(, $lid_level)?; pull $pull, rail [$($start $supply)?],
            initial {
                $(($rail, $start),)? $(($release, High),)? $(($enable, Low),)?
                $(($idle, High),)?
            }
            key_line: [$($line, $keypull, $secondpull $(, $thirdpull)?)?],
            deadline: $deadline, timebase: $timebase,
            motor_executor: $executor, motor_tick: $tick,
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
                tach: $tach, door: $door,
                $(lid: $cover,)? $(rail: $rail,)? $(release: $release,)?
                $(key: $first, key2: $second, $(key3: $third,)?)?
                $(rear_button: $rear,)? $(buzzer_enable: $enable,)? $(idle_high: $idle,)?
            }
        }
    };
    ($($items:tt)+) => {
        segment_assembly! { $($items)+ }
    };
}
