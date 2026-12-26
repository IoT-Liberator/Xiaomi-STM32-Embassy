# CA4 humidifier model

The application handles numeric MIoT requests for `zhimi.humidifier.ca4`.
Power, fan level and target humidity determine the requested humidification
mode. Drying, alarm, brightness, physical-control lock and cleaning requests
are stored as separate settings. The default off state, automatic fan level
and 50% target are initial conditions for local tests. Settings are volatile.

Fault code, water level, temperature, relative humidity and motor speed come
from an observation snapshot. A missing measurement returns an unavailable
result. Water level uses the raw range 0–128 in the specification. Temperature
is supplied in tenths of a degree Celsius and encoded as a decimal. Automatic
humidity control, drying and cleaning cycles, low-water response, persistence
and actual motor control require an implementation qualified on a board.
The model is a library with no startup code or motor output adapter.

The property addresses and types are from the
[CA4 MIoT specification](https://home.miot-spec.com/spec/zhimi.humidifier.ca4)
and the [community UART configuration](https://github.com/dhewg/esphome-miot/pull/32).
The two sources give different roles to 2:11, so the model exposes measured
speed at 7:1 and leaves direct speed setting outside the supported subset.
