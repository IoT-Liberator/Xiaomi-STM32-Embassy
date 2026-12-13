# PM2008M UART protocol

> **Source:** Cubic Sensor and Instrument Co., *Specification: Laser Particle Sensor Module, item PM2008M-M*, version
> **V0.3**, dated 2020-06-03 (sections "UART Communication Protocol" and "Dimensions and Connector"). The PDF is kept
> outside this repository. This page restates only the serial interface in our own words; the module also has an I²C
> interface, which is not covered here.

The last section records how the sensor in the AC-M6-B01 differs from the manual. The Plantower protocol that the
purifier actually receives is in [PMS5003_UART.md](PMS5003_UART.md).

## Interface

| Item | Value |
|---|---|
| Baud rate | 9600 bit/s |
| Format | 8 data bits, no parity, 1 stop bit |
| Logic level | 3.3 V TTL, 5 V tolerant; the module needs 5 V ± 0.1 V |
| Byte order | Multi-byte values are big-endian (high byte first) |
| Mode after power-up | Continuous measurement; a changed mode is not kept over a power cycle |
| First reading | Within 8 s of power-up |
| Range | 0 to 5000 µg/m³, resolution 1 µg/m³ |

| Pin | Name | Function |
|---|---|---|
| 1 | NC | Factory test; leave open |
| 2 | CTL | High or open: UART; low: I²C |
| 3 | RESET | Open: running; low: reset. Pulled up inside |
| 4 | TXD/SCL | Sensor serial output (host RX) |
| 5 | RXD/SDA | Sensor serial input (host TX) |
| 6 | SET | High or open: running; low: sleep. Pulled up inside |
| 7 | GND | Ground |
| 8 | VCC | 5 V supply |

## Frame format

Unlike the Plantower sensors, this protocol is strictly request and answer: the host sends a command frame starting with
`0x11` and the module answers with a frame starting with `0x16`.

| Field | Size | Host to module | Module to host |
|---|---|---|---|
| Head | 1 | `0x11` | `0x16` |
| LEN | 1 | Number of bytes in CMD + DATA | Same |
| CMD | 1 | Command code | Echo of the command code |
| DATA | LEN − 1 | Parameters (none for a plain read) | Result |
| CS | 1 | Checksum | Checksum |

The checksum is `256 − (Head + LEN + CMD + DATA…) mod 256`, so all bytes of a valid frame, CS included, add up to 0
modulo 256. Every example in the manual satisfies this.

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
| `0x0C` | Start or stop measuring | — | `11 03 0C DF1 1E CS`; DF1 `02` start, `01` stop | DF1: `02` running, `01` stopped |
| `0x0D` | Measuring time (single mode) | `11 01 0D E1` | `11 03 0D T_hi T_lo CS` | T_hi T_lo, seconds |
| `0x05` | Timing mode period | `11 01 05 E9` | `11 03 05 X_hi X_lo CS` | X_hi X_lo, seconds |
| `0x06` | Dynamic mode | `11 01 06 E8` | `11 02 06 DF1 CS`; DF1 `01` on, `00` off | DF1 |
| `0x07` | Calibration coefficient | `11 01 07 E7` | `11 02 07 DF1 CS` | DF1 = 70…150, meaning 0.70…1.50 |
| `0x08` | Laser diode | `11 01 08 E6` | `11 02 08 04 E1` turns the laser off | Laser state (`04` after turning it off) |
| `0x1E` | Software version | `11 01 1E D0` | — | 13 ASCII bytes, for example `PM V1.26.5.28` |
| `0x1F` | Serial number | `11 01 1F CF` | — | 10 bytes = five big-endian 16-bit numbers |

Only the read requests are safe to try on an unknown unit. Every write changes how the module measures until its next
power-up, and a write of `0x07` changes PM1.0, PM2.5 and PM10 by the coefficient.

Serial number example from the manual: `00 00 00 7E 09 07 07 0E 0D 72` is the words 0, 126, 2311, 1806, 3442, printed as
"126 2311 1806 3442".

### Measurement answer (`0x0B`)

The 52 data bytes DF1…DF52 hold 4-byte big-endian values:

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
| Single | After the time is set the module stops; each start command then runs one measurement of that length (minimum 36 s) |
| Timing | Runs a 36 s measurement every X seconds, X from 60 s to 18 h |
| Dynamic | 30 s cycles. A 3 s check is compared with the previous value; on a change above 10 µg/m³ or 10 % it measures for a further 16 s, otherwise it keeps the old value. The laser is off for the rest of each cycle |

## Differences seen on the AC-M6-B01

These are observations from the bench unit and from v17, not from the manual.

| Item | Manual | Seen on the purifier |
|---|---|---|
| Who talks first | Module answers only when asked | The replacement sensor (a PM2008MZ V3, header `0x43`) sends 32-byte Plantower-style frames by itself |
| Frame header | `0x16`, then LEN | `0x43 0x4D`, then length `0x001C` |
| Data | Three PM sizes, two references, six counts | Only PM2.5 is filled (CF=1 and atmospheric words equal); all other words are 0 |
| Range | 0 to 5000 µg/m³ | The PM2.5 field stops at 2300 |
| Commands | `0x11` frames | v17 never sends `0x11` frames; its only command is Plantower-style `0x59` |

So the Xiaomi variant runs firmware that emulates the Plantower stream. It still accepts the Cubic `0x11` read requests
(bench, 2026-12-04): version, serial number and calibration coefficient are answered, the full measurement carries no
data, and the first request stops the stream until a low pulse on SET ([DRIVER_PMS.md](DRIVER_PMS.md)).
