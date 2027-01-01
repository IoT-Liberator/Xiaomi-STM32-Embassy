# PM2008M UART protocol

The [shared driver](../../../mcu/crates/drivers/pms/src/driver.rs) sends Cubic
identity requests on all eight purifier profiles when the first usable
frame is H43 or a [change to H43](particles.md#h43-identity-and-calibration)
is confirmed. The replacement PM2008MZ V3 normally
sends [Plantower-style frames](pms5003-uart.md). On the 3H bench sensor
even an identity read stopped the spontaneous stream.

The tables describe the UART interface from Cubic Sensor and Instrument Co.,
*Specification: Laser Particle Sensor Module, item PM2008M-M*, V0.3,
2020-06-03, sections “UART Communication Protocol” and “Dimensions and Connector”.

## Interface

| Item | Value |
|---|---|
| Baud rate | 9600 bit/s |
| Format | 8 data bits, no parity, 1 stop bit |
| Logic level | 3.3 V TTL, 5 V tolerant. The module needs 5 V ± 0.1 V |
| Byte order | Multi-byte values are big-endian (high byte first) |
| Mode after power-up | Continuous measurement. A power cycle restores the default |
| First reading | Within 8 s of power-up |
| Range | 0 to 5000 µg/m³, resolution 1 µg/m³ |

| Pin | Name | Function |
|---|---|---|
| 1 | NC | Factory test. Leave open |
| 2 | CTL | High or open for UART, low for I²C |
| 3 | RESET | Open for normal operation, low for reset. Internal pull-up |
| 4 | TXD/SCL | Sensor serial output (host RX) |
| 5 | RXD/SDA | Sensor serial input (host TX) |
| 6 | SET | High or open for normal operation, low for sleep. Internal pull-up |
| 7 | GND | Ground |
| 8 | VCC | 5 V supply |

## Frame format

The host sends a request starting with `0x11`. The module replies with a frame starting with `0x16`.

| Field | Size | Host to module | Module to host |
|---|---|---|---|
| Head | 1 | `0x11` | `0x16` |
| LEN | 1 | Number of bytes in CMD + DATA | Same |
| CMD | 1 | Command code | Echo of the command code |
| DATA | LEN − 1 | Parameters (none for a plain read) | Result |
| CS | 1 | Checksum | Checksum |

The checksum is `CS = -(Head + LEN + CMD + sum(DATA)) mod 256`. All bytes including CS sum to zero modulo 256.

```mermaid
sequenceDiagram
    participant H as Host
    participant M as PM2008M
    H->>M: 11 01 1E D0 (read software version)
    M->>H: 16 0E 1E + 13 ASCII bytes + CS
    H->>M: 11 01 1F CF (read serial number)
    M->>H: 16 0B 1F + 10 bytes + CS
    H->>M: 11 02 0B 07 DB (read measurement)
    M->>H: 16 35 0B + 52 bytes + CS
```

## Commands

| CMD | Function | Read request | Write request | Answer DATA |
|---|---|---|---|---|
| `0x0B` | Read measurement | `11 02 0B 07 DB` | — | 52 bytes, see below |
| `0x0C` | Start or stop measuring | — | `11 03 0C DF1 1E CS`, DF1 `02` start, `01` stop | DF1 is `02` when running, `01` when stopped |
| `0x0D` | Measuring time (single mode) | `11 01 0D E1` | `11 03 0D T_hi T_lo CS` | T_hi T_lo, seconds |
| `0x05` | Timing mode period | `11 01 05 E9` | `11 03 05 X_hi X_lo CS` | X_hi X_lo, seconds |
| `0x06` | Dynamic mode | `11 01 06 E8` | `11 02 06 DF1 CS`, DF1 `01` on, `00` off | DF1 |
| `0x07` | Calibration coefficient | `11 01 07 E7` | `11 02 07 DF1 CS` | DF1 = 70…150, meaning 0.70…1.50 |
| `0x08` | Laser diode | `11 01 08 E6` | `11 02 08 04 E1` turns the laser off | Laser state (`04` after turning it off) |
| `0x1E` | Software version | `11 01 1E D0` | — | 13 ASCII bytes, for example `PM V1.26.5.28` |
| `0x1F` | Serial number | `11 01 1F CF` | — | 10 bytes = five big-endian 16-bit numbers |

The table describes the PM2008M-M protocol. The driver uses three Cubic
reads for version, serial number and calibration, then [requests H43 Wake](particles.md#recovery-and-sleep).
It never writes calibration. Even a read can interrupt the H43 stream.

The manual’s serial example `00 00 00 7E 09 07 07 0E 0D 72` decodes to 0, 126, 2311, 1806, 3442, printed as
"126 2311 1806 3442".

### Measurement answer (`0x0B`)

The first 48 bytes hold twelve four-byte big-endian values. Four status and reserved bytes follow.

| DF | Value | Unit |
|---|---|---|
| 1–4 | PM1.0, GRIMM-referenced | µg/m³ |
| 5–8 | PM2.5, GRIMM | µg/m³ |
| 9–12 | PM10, GRIMM | µg/m³ |
| 13–16 | PM1.0, TSI-referenced | µg/m³ |
| 17–20 | PM2.5, TSI | µg/m³ |
| 21–24 | PM10, TSI | µg/m³ |
| 25–28 | Particles > 0.3 µm | per 0.1 L |
| 29–32 | Particles > 0.5 µm | per 0.1 L |
| 33–36 | Particles > 1.0 µm | per 0.1 L |
| 37–40 | Particles > 2.5 µm | per 0.1 L |
| 41–44 | Particles > 5.0 µm | per 0.1 L |
| 45–48 | Particles > 10 µm | per 0.1 L |
| 49 | Alarm flags, below | — |
| 50–52 | Reserved (used for factory tests) | — |

| DF49 bit | Meaning when set |
|---|---|
| 0 | Fan speed too high |
| 1 | Fan speed too low |
| 2 | Temperature too high |
| 3 | Temperature too low |
| 4–7 | Unused |

## Measuring modes

```mermaid
stateDiagram-v2
    [*] --> Continuous: power-up
    Continuous --> Single: 0x0D, time 36…65530 s
    Single --> Measuring: 0x0C start
    Measuring --> Stopped: time elapsed
    Stopped --> Measuring: 0x0C start
    Continuous --> Timing: 0x05, period ≥ 60 s
    Continuous --> Dynamic: 0x06, data 01
    Single --> Continuous: 0x0D, time FFFF
    Timing --> Continuous: 0x0D, time FFFF
    Dynamic --> Continuous: 0x06, data 00
```

| Mode | Behaviour |
|---|---|
| Continuous | Default. Measures all the time |
| Single | After the time is set the module stops. Each start command then runs one measurement of that length (minimum 36 s) |
| Timing | Runs a 36 s measurement every X seconds, X from 60 s to 18 h |
| Dynamic | 30 s cycles. A change above 10 µg/m³ or 10 % during the 3 s check triggers another 16 s of measurement. Otherwise the sensor keeps the previous value. The laser is off for the rest of each cycle |

## PM2008MZ on the 3H

| Observation | Result on the bench sensor |
| --- | --- |
| Stream | Spontaneous 32-byte frames beginning `43 4D 00 1C` |
| Measurements | Bytes 6–7 and 12–13 repeated the same PM2.5 reading. The largest observed value was 2300 µg/m³. PM1.0, PM10 and particle counts remain unconfirmed. |
| Version, serial and coefficient | Answers to `0x1E`, `0x1F` and `0x07`. The observed version was `PM V3.01.1.01` and the coefficient was 115. |
| Full measurement `0x0B` | `11 02 0B 07 DB` repeatedly returned `16 02 0B 07 D6`. The checksum is valid but there is only one byte of data. The 52-byte PM2008M-M payload is absent. |
| Stream recovery | A one-second low pulse on 3H PA15 restored streaming after the first request. The exact electrical function of that line remains uncertain. |

Cubic `0C` and Plantower `E1` failed to restore this stream. The H43
[UART Wake](particles.md#recovery-and-sleep) used after identification
still needs testing on the PM2008MZ. The PM2005-family request
`11 02 0B 01 E1` remains untested on this sensor. Neither measurement
query is sent by the automatic driver.

The [Cubic answer parser](../../../mcu/crates/drivers/pms/src/cubic.rs) accepts
up to 52 data bytes and checks the length and checksum before returning an
answer. [Parser tests](../../../mcu/crates/drivers/pms/tests/cubic.rs) cover
valid replies, rejected frames and recovery.
