# CA4 humidifier model

The application handles numeric MIoT requests for `zhimi.humidifier.ca4`.
Power, fan level and target humidity determine the requested humidification
mode. Drying, alarm, brightness, physical-control lock and cleaning requests
are stored as separate settings. The default off state, automatic fan level
and 50% target are initial conditions for local tests. The [restart record](src/settings.rs)
keeps the humidity target, brightness, drying and alarm preferences. Power,
cleaning, lock and measurements are cleared on restart.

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
The two sources give different roles to 2:11, so the model exposes measured
speed at 7:1. The raw reference values at 2:9 through 2:11 are available
only when supplied by the simulator. No write can set a speed through them.

## Simulation evidence

The [CA4 scenarios](../../../sim/f0/scenarios/ca4.rs) inject a six-byte
SHT3x frame and independently supplied water, speed and fault observations.
An optional [GPIO peer](../../../sim/f0/scenarios/ca4_bus.rs) checks software
I²C reads on PB10/PB11. NACK or invalid CRC clears the climate observation
until a new sample succeeds. Bus timing and the second sensor are unverified.
The [ARMv6-M runner](../../../sim/f0/README.md) simulates version 0017.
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
