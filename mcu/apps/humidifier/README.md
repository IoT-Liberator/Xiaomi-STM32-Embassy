# Smartmi Evaporative Humidifier 2

See the [humidifier guide](../../../docs/apps/humidifier/README.md) for running the model,
using its radio interface and interpreting control and restart behavior.

The [CA4 product](../../products/humidifier/ca4/mod.rs) declares the
[board](../../boards/humidifier/ca4.rs), valid settings, observed defaults
and numeric MIoT contract for `zhimi.humidifier.ca4`.
The [declaration tests](src/product_tests.rs) check that synthetic limits
apply equally to radio requests, restart records and control decisions.
Power, fan level and target humidity determine the requested humidification
mode. Drying, alarm, brightness, physical-control lock and cleaning requests
are stored as separate settings. Both the generic host model and the CA4 0017
simulation start off in automatic mode with controls unlocked. The generic
target is 50%. CA4 0017 starts at 70% with drying and alarm enabled and
brightness 2. These preferences alone cannot request power.

With the simulated EEPROM filled with 0x01, the reference initialized its
preferences to these values. They survived an explicit OFF request and a
restart. Changing only the stored target demonstrated that 30 and 80 are
valid, while 29 and 81 fall back to 70. Erased or absent memory could also
cause a power request and a locked panel in the reference. The simulator
always starts off and unlocked. Factory programming remains unconfirmed.

The [restart record](src/settings.rs) keeps the humidity target, brightness,
drying and alarm preferences. It also saves the [power counter](src/power_time.rs)
on a radio OFF request. A valid record overrides the initial preferences.
Power, cleaning, lock and measurements are cleared on restart.

Fault code, water level, temperature, relative humidity and motor speed come
from an observation snapshot. A missing measurement returns an unavailable
result. Water level uses the raw range 0–128 in the specification. For a validated
SHT3x sample, [the application](src/state.rs) checks the unrounded temperature
against the −40 to 125 °C range. It rounds Celsius and Fahrenheit separately
from the same sensor word to avoid rounding twice. A caller supplying only
tenths of a degree Celsius gets Fahrenheit converted from that value.
A missing or invalid temperature leaves both values unavailable. For values
just below zero, the reference can emit `-0.0`. The application represents
tenths as signed integers and emits `0.0` for zero on either scale. A byte
comparison still reports this difference.

The [decision function](src/control.rs) compares whole-percent humidity with
the requested target, with no inferred hysteresis. It distinguishes missing
data, a reported fault, an empty tank and a satisfied target. Drying and
cleaning are settings only. Motor control remains unqualified.
The model is a library with no startup code or motor output adapter.

The property addresses and types are from the
[CA4 MIoT specification](https://home.miot-spec.com/spec/zhimi.humidifier.ca4)
and the [community UART configuration](https://github.com/dhewg/esphome-miot/pull/32).
The two sources give different roles to 2:11. In a CA4 0017 simulation,
changing the pulse rate on PA11 changed the speed at 7:1 while 2:11
remained at its startup value of 200. The byte at 2:10 started at zero.
Both fields stayed constant across the tested power, climate and EEPROM
inputs. Their physical meaning and any later transitions remain unknown.

A read of 2:3 on revision 0017 returns `-4001`. Writes with boolean and
numeric values return `-4002` and leave all settings unchanged. The field
has no assigned function. Other unknown addresses keep their own status
and position in a batch.

When [`PRODUCT.protocol.reference("0017")`](../../crates/smartmi-link/src/identity.rs)
returns `Some(reference)`, pass that reference to
[`Humidifier::for_revision(&PRODUCT, reference)`](src/state.rs) to use
these startup values. A reference from another product is rejected. Use
`Humidifier::new(&PRODUCT)` for a model-only exchange. The simulator can override the 2:10 byte and 2:11 word independently
for one snapshot. An out-of-width value makes just that field unavailable.
The next ordinary observation or restart restores the startup values.
Generic fixtures still accept two full-width words. Mailbox offset 0x34
is reserved. Neither field sets a speed.

## Powered seconds

A controlled CA4 simulation with an erased or zero-filled EEPROM and a
valid SHT3x peer showed that 2:9 advances once per whole application second
while power is requested. This includes an empty tank with zero reported
rotation. It cannot establish actual motor runtime. Changing the phase of
the ON request changed the delay to the first increment. The counter keeps
the clock phase while off, and reading or replacing a sensor snapshot
does not set it.

An OFF request preserved the total across a simulated restart. Interrupting
the session while on lost the unfinished interval, even after changing the
humidity target. The two-slot simulator journal preserves this distinction.
A zero last word remains valid for older records. A nonzero checkpoint uses
the high bit as a format marker and the low 31 bits for seconds. The existing
checksum covers the entire record. The simulation saturates at the largest
signed wire integer. Rollover, actual EEPROM timing and the physical layout
are unverified.

## Simulation evidence

The [CA4 scenarios](../../../sim/cortexsim/tests/fan_humidifier/ca4.rs) inject a six-byte
SHT3x frame and independently supplied water, speed and fault observations.
An optional [GPIO peer](../../../sim/cortexsim/tests/fan_humidifier/ca4_bus.rs) checks software
I²C reads on PB10/PB11. NACK or invalid CRC clears the climate observation
until a new sample succeeds. Bus timing and the second sensor are unverified.
The [ARMv6-M runner](../../../sim/cortexsim/firmware/fan_humidifier/README.md) simulates version 0017.
It announces the MCU version before the model and BLE product 1366.
Only empty downlink slots carry coalesced changes. Unavailable sensor values
are omitted. The session remembers the last acknowledged observation.

In a reference simulation with GPIOC clocked before entry, targets of
30, 31, 79 and 80 percent were accepted. Values 29 and 81 returned -4002.
Without an I²C peer, changing the idle input level also changed the apparent
temperature, power and lock. Those values do not establish factory defaults.
Fan-level writes were refused with no water reading above zero in that setup.
With an explicit zero-water sample, the model refuses level changes.
It never infers a switch polarity or other physical interlock from this run.
