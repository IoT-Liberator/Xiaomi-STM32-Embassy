# CA4 humidifier model

The application handles numeric MIoT requests for `zhimi.humidifier.ca4`.
Power, fan level and target humidity determine the requested humidification
mode. Drying, alarm, brightness, physical-control lock and cleaning requests
are stored as separate settings. The default off state, automatic fan level
and 50% target are initial conditions for local tests. Settings are volatile.

Fault code, water level, temperature, relative humidity and motor speed come
from an observation snapshot. A missing measurement returns an unavailable
result. Water level uses the raw range 0–128 in the specification. Temperature
is supplied in tenths of a degree Celsius. The Celsius and Fahrenheit getters
share that observation. Conversion rounds to the nearest tenth of a degree.
A missing or invalid observation leaves both values unavailable. Automatic
humidity control, drying and cleaning cycles, low-water response, persistence
and actual motor control require an implementation qualified on a board.
The model is a library with no startup code or motor output adapter.

The property addresses and types are from the
[CA4 MIoT specification](https://home.miot-spec.com/spec/zhimi.humidifier.ca4)
and the [community UART configuration](https://github.com/dhewg/esphome-miot/pull/32).
The two sources give different roles to 2:11, so the model exposes measured
speed at 7:1 and leaves direct speed setting outside the supported subset.


## Simulation evidence

The [CA4 scenarios](../../../sim/f0/scenarios/ca4.rs) inject a six-byte
SHT3x frame and independently supplied water, speed and fault observations.
The [ARMv6-M runner](../../../sim/f0/README.md) simulates version 0017.
It announces the MCU version before the model and BLE product 1366.
Only empty downlink slots carry coalesced changes. Unavailable sensor values
are omitted. The session remembers the last acknowledged observation.

In a reference simulation with GPIOC clocked before entry, targets of
30, 31, 79 and 80 percent were accepted. Values 29 and 81 returned -4002.
Without an I²C peer, changing the idle input level also changed the apparent
temperature, power and lock. Those values do not establish factory defaults.
Fan-level writes were refused with no water reading above zero in that setup.
The model exposes requested fan levels independently of an actuator and makes
no inference about a water interlock from that experiment.
