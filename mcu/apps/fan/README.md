# Smartmi fan application

Choose a [product declaration](../../products/fan/mod.rs) in the table below.
It selects the board, [gear presets](../../products/fan/wind.rs), panel actions,
startup preferences and radio contract. The [fan guide](../../../docs/apps/fan/README.md)
covers the controls and UART examples.

The [fan](src/lib.rs) holds the requested state. The [property map](src/properties.rs)
translates two radio dialects into that state. The [shared link](../../crates/smartmi-link/src/lib.rs)
handles line framing, polling and revision-specific replies. The [board profiles](../../boards/fan/lib.rs)
describe observed pins and peripherals. No application request can drive an output.

| Product and model ID | MCU revisions inspected | Property dialect |
| --- | --- | --- |
| [Standing Fan 2](../../products/fan/za3/mod.rs) · `zhimi.fan.za3` | 0013 | Named MiIO |
| [Standing Fan 2S](../../products/fan/za4/mod.rs) · `zhimi.fan.za4` | 0013, 0014 | Named MiIO |
| [Standing Fan 3](../../products/fan/za5/mod.rs) · `zhimi.fan.za5` | 0018, 0024 | Numeric MIoT |

## What the simulation models

The reference applications ran offline on the CortexSim STM32F030C8 model
with a synthetic radio. They accessed timer offsets that the model reports
as unsupported. The measurements below describe the simulations that
continued after those diagnostics. The exact MCU and populated components
remain unconfirmed.

All three models start off at 1% speed with swing disabled, no child lock
and no timer. ZA3 and ZA4 report gear 0 until the first power or gear
selection. ZA5 reports gear 1. Cold preferences depend on the response
from the simulated memory.

| Models | Memory at boot | Mode | Angle | Brightness | Buzzer |
| --- | --- | --- | --- | --- | --- |
| ZA3, ZA4 | Erased | Straight | 120° | 0 | 2 |
| ZA3, ZA4 | Absent | Straight | 0° | 0 | 0 |
| ZA5 | Erased | Straight | 120° | 100 | On |
| ZA5 | Absent | Natural | 120° | 0 | Off |

The [restart record](src/settings.rs) retains speed, mode, swing, angle and
indicator preferences. A running ZA5 0018 can retain its lock. ZA5 0024
clears it. Both start off even when the 0018 reference would have restored
power. No model restores a timer. The legacy models restore buzzer level 1
as 2, as observed after reset.

The [simulated store](../../../sim/cortexsim/firmware/fan_humidifier/src/storage.rs) applies missing-memory
preferences only at cold start. When storage returns, pending edits, a
new accepted command or a panel action trigger recovery. The lock and speed
are recovered before the panel action is evaluated. Untouched preferences come from the
latest valid record or the erased defaults. Losing storage during a live
session preserves the existing settings. The [storage tests](../../../sim/cortexsim/tests/fan_humidifier/storage.rs)
also cover corrupt records and a reset between writes.

Each fan image configures PA3 in AF0 with TIM15 channel 2 capturing input
edges and its interrupt enabled. In a separate experiment the host toggled
that input every 10 ms after 2.2 s. The sustained runs no longer produced
the simulated stall. This is a repeatable input dependency on the emulator.
The electrical signal, pulse scale and physical protection limits remain
unknown. The profile only records the pin configuration.

The [virtual panel](../../../sim/cortexsim/tests/fan_humidifier/panel.rs) supplies decoded
gestures. The ZA3 and ZA4 panels also sample a held stop. Unlocking while it
remains asserted cancels demand and the timer. Releasing it before unlock
leaves the request unchanged. The stop is volatile. On ZA5, a short
speed action starts at the retained setting or selects the
next preset while running. A swing action toggles oscillation only while on.
The lock at the time of release inhibits both actions. A separate stop action
cancels the timer even under lock. A hold produces a single stop event with
no subsequent short action.

In simulations of 0018 and 0024, changing the sampling phase altered the
response to short input pulses. The locked revisions also disagreed near
the transition to a long hold. The application consumes a decoded event
and assigns no debounce interval, pin polarity or physical threshold.

The [speed model](src/wind.rs) retains an exact percentage when one is requested.
The [declaration tests](src/product_tests.rs) substitute three presets and
a different panel, then verify the radio, restart record and gestures.
See [gear presets and percentage ranges](../../../docs/apps/fan/README.md#power-and-controls)
for the transitions measured in both dialects.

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
  valid sample arrives. In both revisions, corrupting either CRC still
  produced readings in the reference simulation. The candidate rejects
  these samples. The [sensor scenarios](../../../sim/cortexsim/tests/fan_humidifier/climate.rs)
  exercise I2C2, both SHT3x addresses and failure recovery with synthetic frames.
* Both ZA5 revisions answered some multi-property writes with one status,
  sometimes rejecting even the first item. An ON followed by OFF in a single
  request left both reference simulations on. Sending the requests separately
  left both off. The shared link returns a status for each item and commits
  only when the full reply fits. This preserves a trailing power-off request.
* In one ZA5 0018 simulation with undriven inputs, an acknowledged lock
  request read back as unlocked shortly before a restore notification.
  Driving only the simulated PB12 input high after 300 ms changed the
  readback to locked and no restore was observed in the same window.
  This does not establish a physical button assignment or reset policy.
* The [fault scenarios](../../../sim/cortexsim/tests/fan_humidifier/decision.rs) supply a stall
  diagnosis and check the legacy or numeric event and power-off. They do
  not determine a physical timeout or feedback pin.
* The simulation models settings and time. It does not qualify a motor, feedback
  path, interlock, display, EEPROM layout, radio update or loader.

From `mcu/`, run `cargo test --locked -p fan -p fan-boards` for host checks.
With the `thumbv6m-none-eabi` target installed, run
`cargo test --locked --release --manifest-path ../sim/cortexsim/Cargo.toml --test fan_humidifier`
for the [UART scenarios](../../../sim/cortexsim/tests/fan_humidifier/fan.rs) on the simulated core.
The host supplies the simulation probe’s vectors. The probe has no release image.
