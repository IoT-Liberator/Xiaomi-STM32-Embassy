# Smartmi fan application

The [fan](src/lib.rs) holds the requested state. The [property map](src/properties.rs)
translates two radio dialects into that state. The [shared link](../../crates/smartmi-link/src/lib.rs)
handles line framing, polling and revision-specific replies. The [board profiles](../../boards/fan-boards/src/lib.rs)
describe observed pins and peripherals. No application request can drive an output.

| Model ID | MCU revisions inspected | Property dialect |
| --- | --- | --- |
| `zhimi.fan.za3` | 0013 | Named MiIO |
| `zhimi.fan.za4` | 0013, 0014 | Named MiIO |
| `zhimi.fan.za5` | 0018, 0024 | Numeric MIoT |

## What the simulation models

The reference applications ran offline on the CortexSim STM32F030C8 model
with a synthetic radio and an erased EEPROM peer. Their runs continued past
unmodeled register accesses, including I2C2 own-address and timer registers.
The resulting UART exchanges identify settings behaviour under those conditions.
The exact MCU and populated components remain unconfirmed.

All three models start off, in straight mode, at 1% speed with swing disabled,
a 120° angle, no child lock and no timer. ZA3 and ZA4 report gear 0 until the
first power or gear selection, with brightness 0 and buzzer level 2. ZA5 reports
gear 1, brightness 100 and buzzer enabled. These values depend on the EEPROM
fixture. With no EEPROM peer, ZA5 instead reported natural mode, zero brightness
and a disabled buzzer. The [restart record](src/settings.rs) retains the
observed speed, mode, swing, angle and indicator preferences. A running
ZA5 0018 can retain its lock. ZA5 0024 clears it. Both start off even when
the 0018 reference would have restored power. No model restores a timer.
The legacy models restore buzzer level 1 as 2, as observed after reset.

The [speed model](src/wind.rs) retains an exact percentage when one is requested.
A gear request selects the corresponding preset. Both dialects showed the same
presets and the same transitions at 27/28, 54/55 and 80/81 percent.

| Gear | Preset | Percentages reporting this gear |
| --- | --- | --- |
| 1 | 1% | 1–27 |
| 2 | 35% | 28–54 |
| 3 | 74% | 55–80 |
| 4 | 100% | 81–100 |

A valid gear request switches on any fan. ZA5 also accepts a percentage while
off. Both dialects allow panel settings while off and reject changes to mode,
swing, angle and the off delay. ZA3 and ZA4 also require power for the named
speed setters. Their `natural_level` replaces the current speed. Setting it to
zero keeps that speed and restores straight mode. A nonzero `speed_level` also
selects straight mode. ZA5 preserves the selected mode on speed changes.
Setting an angle enables swing in both dialects.

## Limits and checks

* ZA5 reference runs reported 25.0 °C and 50% before a sample arrived, even
  with no sensor peer. The application reports missing measurements until a
  valid sample arrives. The [sensor scenarios](../../../sim/f0/scenarios/climate.rs)
  exercise I2C2, both SHT3x addresses and failure recovery with synthetic frames.
* Some ZA5 reference batches processed only the first SET. The shared link
  returns a status for each item and commits only when the full reply fits.
  This preserves a trailing power-off request.
* One ZA5 run with floating inputs lost a child-lock setting during an
  autonomous restore. Driving the inputs high changed the initial power state
  and both revisions retained the setting. The application treats child lock
  as a setting. Button wiring and restore behaviour remain unresolved.
* The [fault scenarios](../../../sim/f0/scenarios/decision.rs) supply a stall
  diagnosis and check the legacy or numeric event and power-off. They do
  not determine a physical timeout or feedback pin.
* The simulation models settings and time. It does not qualify a motor, feedback
  path, interlock, display, EEPROM layout, radio update or loader.

From `mcu/`, run `cargo test --locked -p fan -p fan-boards` for host checks.
With the `thumbv6m-none-eabi` target installed, run
`cargo test --locked --release --manifest-path ../sim/cortexsim/Cargo.toml --test f0`
for the [UART scenarios](../../../sim/f0/scenarios/fan.rs) on the simulated core.
The simulation probe has no boot vectors or release image.
