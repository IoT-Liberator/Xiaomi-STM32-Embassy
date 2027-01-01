# Smartmi Evaporative Humidifier 2

[Evaporative Humidifier 2 product](../../products/humidifier/ca4.md) · [Numeric MIoT](../../protocols/miot/README.md)

[Control panel](../../boards/smartmi.md#control-panels) · [Board map](../../boards/humidifier/ca4.md) · [Radio properties](#read-and-write-over-the-simulated-radio) · [Local tests](#try-it-locally)

The CA4 model in this repository covers `zhimi.humidifier.ca4`, MCU revision
`0017`. You can exercise its numeric MIoT settings, sensor reporting, control
decisions and restart behavior on a computer. The MCU application is a library.
The ARM probe runs in CortexSim. There is no CA4 installation image or motor
adapter, and physical qualification is pending.

The [physical panel](../../boards/smartmi.md#control-panels) normally shows
relative humidity. While filling, it shows the water level as a percentage.
The original application updates segments and indicators. The display
controller part number remains unknown.

## Try it locally

From the repository root, enter the MCU workspace and run the host tests.
With the `thumbv6m-none-eabi` target installed for the pinned toolchain, run
the public CortexSim suite to exercise the UART and simulated peripheral paths.

```sh
cd mcu
cargo test --locked -p humidifier
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test fan_humidifier
```

Open the [CA4 radio scenarios](../../../sim/cortexsim/tests/fan_humidifier/ca4.rs) to follow the exact
bytes exchanged with the simulated radio. The [CortexSim runner guide](../../../sim/cortexsim/firmware/fan_humidifier/README.md)
explains the probe and its reset harness. The [reference comparison guide](../../../sim/comparison/smartmi/README.md)
describes the separate authorized OEM runs and their limitations. The public
candidate tests run without OEM firmware.

## Read and write over the simulated radio

Use one `down get_properties` line with service and property ID pairs, or one
`down set_properties` line with service ID, property ID and value triplets.
A carriage return terminates each line. Send the line in response to
`get_down` and acknowledge the `result` with `ok`. Results preserve request
order. Each property has a status and a successful read also includes a value.
The revision-aware session can report changes in empty downlink slots.
Unavailable measurements are omitted from those reports. See the [link code](../../../mcu/crates/smartmi-link/src/lib.rs)
and [report cases](../../../sim/cortexsim/tests/fan_humidifier/reports.rs).

The following exchange comes from the
[empty-tank test](../../../sim/cortexsim/tests/fan_humidifier/ca4.rs#L100). With a valid zero-water sample,
the target and OFF writes succeed and the fan level write returns `-4002`.

```text
down set_properties 2 6 51 2 5 1 2 1 false
result 2 6 0 2 5 -4002 2 1 0
down get_properties 2 7 2 6 2 1
result 2 7 0 0 2 6 0 51 2 1 0 false
```

A successful read of zero water is `2 7 0 0`. A missing water observation
returns `2 7 -4004`. For CA4 0017, an unknown read returns `-4001`, an
unknown write returns `-4003`, and writes to read-only properties return
`-4002`. Out-of-range target, level and brightness writes also return
`-4002`. The unassigned address `2:3` returns `-4001` on reads and
`-4002` on writes. Each rejection leaves the corresponding state untouched.
The [property handlers](../../../mcu/apps/humidifier/src/properties.rs) and
[revision-aware status mapping](../../../mcu/crates/smartmi-link/src/numeric.rs)
define the full contract.

| Service:property | Field | Access | Type and range |
| --- | --- | --- | --- |
| 2:1 | Power request | Read and write | Boolean |
| 2:2 | Observed fault code | Read | Integer 0–15 |
| 2:5 | Fan level selection | Read and write | Integer 0 for automatic, 1–3 for manual |
| 2:6 | Humidity target | Read and write | Integer 30–80% RH |
| 2:7 | Observed water level | Read | Raw integer 0–128 |
| 2:8 | Drying preference | Read and write | Boolean |
| 2:9 | Powered seconds | Read | Integer seconds while power is requested |
| 2:10 | Auxiliary byte | Read | Integer with a CA4 0017 starting value of 0 |
| 2:11 | Auxiliary word | Read | Integer with a CA4 0017 starting value of 200 |
| 3:7 | Observed temperature | Read | Decimal °C with one fractional digit, −40.0 to 125.0 |
| 3:8 | Observed temperature | Read | Decimal °F with one fractional digit, −40.0 to 257.0 |
| 3:9 | Observed relative humidity | Read | Integer 0–100% RH |
| 4:1 | Alarm preference | Read and write | Boolean |
| 5:2 | Brightness preference | Read and write | Integer 0–2 |
| 6:1 | Physical-control lock request | Read and write | Boolean |
| 7:1 | Observed rotational speed | Read | Integer 0–2000 RPM |
| 7:5 | Cleaning request | Read and write | Boolean |

The controller returns `2:9` through `2:11` on request and omits them
from [automatic reports](../../../mcu/apps/humidifier/src/properties.rs).
The auxiliary byte and word have unknown physical meanings. In the 0017
reference simulation, changing the pulse rate on PA11 changed the reported
speed at `7:1`. The value at `2:11` stayed at 200. The
[auxiliary tests](../../../mcu/apps/humidifier/tests/auxiliary.rs) exercise their
independent startup and snapshot behavior. The drying and cleaning fields
store requests only. A change to brightness, alarm or lock is observable on
the wire.

## Water, climate and the control decision

The [decision function](../../../mcu/apps/humidifier/src/control.rs) first checks
the power request. With power off, the decision is `Off`. With power on,
the model checks fault status first. A supplied fault from 1 through 15
returns `Fault(code)`. A missing or out-of-range fault status returns
`Unavailable`. A valid zero fault status allows the water check.

Water zero returns `Empty`. Water from 1 through 128 allows the decision
to continue. Missing and out-of-range water return `Unavailable`. These
are raw protocol units, so a reading of 64 makes no claim about the
percentage of tank capacity. A zero water reading blocks an otherwise
valid fan level write. A level accepted with missing water remains a setting
and the decision stays `Unavailable`.

In automatic mode the latest whole-percent RH observation must be valid.
With fault zero, positive water and a target of 55%, a 54% reading gives
`Requested(Automatic)`. Readings of 55% and 56% give `AtTarget`. Missing
RH gives `Unavailable`. The model uses that single threshold without
hysteresis. A manual level still requires valid fault and water readings
and can give `Requested(Manual)` with missing climate data. These decisions
describe simulated intent. See the [threshold and precedence tests](../../../mcu/apps/humidifier/tests/control.rs).

Each observation replaces the previous snapshot. The
[CA4 sensor scenarios](../../../sim/cortexsim/tests/fan_humidifier/ca4.rs) inject climate bytes and
separate water, speed and fault observations. The [software I²C scenarios](../../../sim/cortexsim/tests/fan_humidifier/ca4_bus.rs)
check the PB10/PB11 SHT3x exchange, both CRC bytes, NACK and recovery on the
next valid sample. A failed climate sample clears climate readings. Valid
water, speed and fault observations can remain available. The [temperature
conversion](../../../mcu/apps/humidifier/src/state.rs) rounds both scales
independently when a validated raw SHT3x word is available. If a host supplies
only rounded Celsius, Fahrenheit is calculated from that rounded value.

## Preferences, power time and restart

The CA4 0017 simulation starts off, unlocked and in automatic mode, with
target 70%, drying and alarm enabled, and brightness 2. A generic host
instance starts with target 50%, brightness 0, drying off and alarm off.
The [application notes](../../../mcu/apps/humidifier/README.md) explain the reference
EEPROM observations behind the revision-specific defaults. The factory
programming on real devices is still unknown.

A valid [settings record](../../../mcu/apps/humidifier/src/settings.rs) restores
target, brightness, drying and alarm. A cold restore clears power, manual
level, cleaning, lock and measurements, and keeps the selected revision.
Invalid records are rejected as a whole. If storage reconnects after an
absent-at-boot simulation, untouched preferences can come from the saved
record while accepted edits and live observations remain in effect. The
[restart tests](../../../mcu/apps/humidifier/tests/restart.rs) cover the record and
the [journal scenarios](../../../sim/cortexsim/tests/fan_humidifier/storage.rs) inject corruption,
interrupted writes and storage absence.

The [power counter](../../../mcu/apps/humidifier/src/power_time.rs) counts application
second boundaries while power is requested, even with zero water and zero
reported speed. An explicit OFF checkpoints the total. If the simulated
session is interrupted while still ON, the uncheckpointed interval is lost
even if a preference was saved in that interval. Treat the field as requested
power time. The [power-time tests](../../../mcu/apps/humidifier/tests/power_time.rs)
exercise the checkpoint, clock phase and saturation.

## Hardware evidence and open questions

The [CA4 board profile](../../../mcu/boards/humidifier/README.md) documents
the observed pin assignments and marks unresolved functions. The
[Smartmi board guide](../../boards/smartmi.md) puts those observations beside
the supported fan reference revisions.

The [reference boot](../../../sim/comparison/smartmi/README.md#evidence-by-revision)
assumes the GPIOC clock is already enabled at application entry. Without
that assumption, the first cold access fails strict peripheral checking.
The original loader is absent, so its handoff remains unverified.

Physical work still needs to confirm the exact MCU and loader handoff,
the second UART peer, the water sensor path, EEPROM layout and write timing,
and the display behavior. Motor and drum sequencing, safe-off states,
fault interlocks, and the drying and cleaning sequences need bench evidence.
The project verifies the listed model behavior under controlled simulation
inputs and supplies no hardware operating procedure for CA4.
