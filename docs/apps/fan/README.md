# Smartmi fan guide

[Standing Fan 2](../../products/fan/za3.md) · [Standing Fan 2S](../../products/fan/za4.md) · [Standing Fan 3](../../products/fan/za5.md)

[Control panels](../../boards/smartmi.md#control-panels) · [Board maps](../../boards/fan/README.md) · [Radio properties](#radio-property-reference) · [Local tests](#reproduce-the-checks)

The fan application models power, wind, swing, panel actions and restart
preferences. CortexSim runs the candidate on a Cortex-M0 probe and exchanges
UART commands with a synthetic radio. Power and speed in this guide are
application requests. The [fan state machine](../../../mcu/apps/fan/src/lib.rs) has no
hardware output path or installable target.

Standing Fan 2, 2S and 3 use status LEDs. See the [panel references](../../boards/smartmi.md#control-panels)
for the visible indicators. Select the simulation profile by radio model
ID and MCU revision.

| Model ID | MCU revision | Radio dialect | Reference region and selector |
| --- | --- | --- | --- |
| `zhimi.fan.za3` | `0013` | Named MiIO | de, 2 |
| `zhimi.fan.za4` | `0013` | Named MiIO | de, 8 |
| `zhimi.fan.za4` | `0014` | Named MiIO | ru, 3 |
| `zhimi.fan.za5` | `0018` | Numeric MIoT | de, 9 |
| `zhimi.fan.za5` | `0024` | Numeric MIoT | i2, 4 |

The [fan profiles](../../../mcu/boards/fan/lib.rs) describe the observed
peripherals. The [application notes](../../../mcu/apps/fan/README.md) record
the different defaults with erased and absent memory.

## Power and controls

- A gear request switches on any profile. ZA5 also starts when it receives a
  valid percentage. ZA3 and ZA4 require power before accepting named speed and
  natural level writes. Mode, swing, angle and the off delay require power on
  every profile. Brightness, buzzer and child lock can be set while off.
- A gear selects a preset. A percentage request retains the exact value in the
  ranges below. Legacy profiles report gear 0 at cold boot until the first
  power-on or speed selection. ZA5 reports gear 1 with erased storage.
- On ZA3 and ZA4, a percentage written with `speed_level` selects straight wind.
  A nonzero `natural_level` selects natural wind at the requested percentage. A
  zero `natural_level` switches back to straight wind and keeps the percentage.
  ZA5 speed writes preserve the mode.
- Setting an angle enables swing. A zero off delay cancels the countdown while
  leaving power on. Reapplying a delay starts a new interval. Readback rounds
  the remaining time up to whole seconds. Expiry or a power-off clears the delay
  and keeps the selected speed.

| Gear | Preset | Percentages reporting this gear |
| --- | --- | --- |
| 1 | 1% | 1–27% |
| 2 | 35% | 28–54% |
| 3 | 74% | 55–80% |
| 4 | 100% | 81–100% |

Follow the [wind model](../../../mcu/apps/fan/src/wind.rs) and
[UART tests for settings and countdowns](../../../sim/cortexsim/tests/fan_humidifier/fan.rs).

### Panel actions

The [decoded panel actions](../../../mcu/apps/fan/src/panel.rs) cover two behaviors.
On ZA3 and ZA4, a held stop takes effect when the panel unlocks while the stop
is still asserted. A stop released before unlocking has no effect.

On ZA5, a short speed action starts at the retained setting or steps to the next
gear while running. A swing action toggles oscillation while running. Lock
inhibits both actions. A decoded stop still cancels power and the timer under
lock.

The [panel scenarios](../../../sim/cortexsim/tests/fan_humidifier/panel.rs) use virtual inputs and leave
physical button identity, polarity and hold thresholds open.

## Radio property reference

The [fan property map](../../../mcu/apps/fan/src/properties.rs) defines the
application types and ranges. The shared link implements
[named MiIO](../../../mcu/crates/smartmi-link/src/legacy.rs) and
[numeric MIoT](../../../mcu/crates/smartmi-link/src/numeric.rs) framing. Named writes
prepend `set_` to the property name. Numeric IDs are shown as service and
property pairs.

| Setting | ZA3 and ZA4 | ZA5 |
| --- | --- | --- |
| Power | `power`, `"on"` or `"off"` | `2 1`, Boolean |
| Wind mode | `mode`, `"normal"` or `"natural"` | `2 7`, 1 straight or 0 natural |
| Gear | `fan_level`, writes 1–4 | `2 2`, writes 1–4 |
| Percentage | `speed_level`, 1–100 | `6 8`, 1–100 |
| Natural wind level | `natural_level`, 0–100 | Set mode and percentage with their separate properties |
| Swing | `angle_enable`, `"on"` or `"off"` | `2 3`, Boolean |
| Swing angle | `angle`, 0–120 degrees | `2 5`, 30–120 degrees |
| Child lock | `child_lock`, `"on"` or `"off"` | `3 1`, Boolean |
| Buzzer | `buzzer`, 0–2 | `5 1`, Boolean |
| Brightness | `led_b`, 0–2 | `4 3`, 0–100 |
| Off delay | `poweroff_time`, 0–2,147,483,647 seconds | `2 10`, 0–36,000 seconds |
| Humidity | — | `7 1`, read-only whole percent |
| Temperature | — | `7 7`, read-only Celsius to one decimal place |

Each line below ends with a carriage return on the wire. The exchanges are taken
from the [candidate fan scenarios](../../../sim/cortexsim/tests/fan_humidifier/fan.rs).

### ZA3 and ZA4

Gear 2 starts the request at 35% and natural level 61 changes the reported gear
to 3.

```text
down set_fan_level 2
result "ok"
down set_natural_level 61
result "ok"
down get_prop "mode","fan_level","speed_level","natural_level"
result "natural",3,61,61
```

### ZA5

A write can set several properties in order. The reply returns a status per
item. Here brightness and speed persist and the final OFF cancels the running
request.

```text
down set_properties 4 3 42 6 8 74 2 1 false
result 4 3 0 6 8 0 2 1 0
down get_properties 4 3 6 8 2 1
result 4 3 0 42 6 8 0 74 2 1 0 false
```

The [batch tests](../../../sim/cortexsim/tests/fan_humidifier/fan.rs) also exercise repeated IDs and
report invalid values with status `-4003`, while keeping valid writes in order.
The shared link commits the writes only if the full reply fits. A legacy named
speed write while off returns `error "device_poweroff" -6011`. ZA5 mode, swing,
angle and delay writes while off return item status `-4004`.

## Restart, climate and faults

| Situation | Candidate behavior | Scenario |
| --- | --- | --- |
| Reset after setting speed, mode, swing, angle and indicators | Restores saved preferences. Starts off with no timer on every revision. Legacy buzzer level 1 restores as 2. ZA5 0018 can restore a lock saved while running. ZA5 0024 clears it. | [Storage and restart](../../../sim/cortexsim/tests/fan_humidifier/storage.rs) |
| Storage disappears, returns or loses power during a write | Preserves current settings during an outage. On recovery, merges accepted edits with the usable saved record. An interrupted write leaves the last complete usable record available. | [Storage recovery](../../../sim/cortexsim/tests/fan_humidifier/storage.rs) |
| ZA5 sensor absent or a frame fails validation | Reports climate unavailable until a valid sample arrives. A rejected frame clears stale readings. Tests exercise address NACK, both CRC bytes and recovery. | [Climate scenarios](../../../sim/cortexsim/tests/fan_humidifier/climate.rs) |
| Injected stall while running | Cancels power and the off delay. The link retries the notification when its acknowledgment is lost. Legacy emits `event fault "motor_stuck"`. ZA5 emits `event_occured 6 1 6 "stuck"` with the protocol spelling. | [Fault scenarios](../../../sim/cortexsim/tests/fan_humidifier/decision.rs) |

The storage harness uses a [simulated journal](../../../sim/cortexsim/firmware/fan_humidifier/src/storage.rs).
Reproducing saved behavior in that harness leaves the physical EEPROM layout and
write timing open. An injected stall supplies a diagnosis. The feedback signal,
scale and trip thresholds still require bench measurement.

## Reproduce the checks

From `mcu/`, run the host tests and the fan and humidifier scenarios. The second command needs
the `thumbv6m-none-eabi` target and runs the fan scenarios within the shared
CortexSim suite.

```sh
cargo test --locked -p fan -p fan-boards
cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml --test fan_humidifier
```

The [OEM comparison guide](../../../sim/comparison/smartmi/README.md) lists the fixed UART
oracles, boot conditions and verdicts by revision. Reference execution starts at
the application vectors without the original loader. After a strict timer
diagnostic or an interrupted UART frame, even a matching reply remains
[`EMULATOR_UNCERTAIN`](../../../sim/comparison/smartmi/README.md#timer-sensitivity).

The [comparison notes](../../../sim/comparison/smartmi/differences.md#za5-timing-and-batches)
describe intentional candidate behavior for ZA5 restart, invalid sensor frames
and batches that end in OFF.

Physical MCU identification, motor and swing drives, feedback and protections,
display, EEPROM and loader behavior still need qualification. There is no fan
image for installation or update.
