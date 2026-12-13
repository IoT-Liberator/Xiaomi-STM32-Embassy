# PMS5003 UART protocol

> **Source:** Plantower, *Digital universal particle concentration sensor: PMS5003 series data manual*, version **V2.3**,
> dated 2016-06-01 (Appendix I "transport protocol, active mode" and Appendix II "transport protocol, passive mode", plus
> the pin definition and output sections). The PDF is kept outside this repository. This page restates only the serial
> interface in our own words; consult the manual for electrical, mechanical and accuracy data.

The last section records where the sensors and the v17 firmware in the AC-M6-B01 differ from the manual. The driver is
described in [DRIVER_PMS.md](DRIVER_PMS.md).

## Interface

| Item | Value |
|---|---|
| Baud rate | 9600 bit/s |
| Format | 8 data bits, no parity, 1 stop bit |
| Logic level | 3.3 V TTL (low < 0.8 V, high > 2.7 V); the sensor itself needs 5 V for its fan |
| Byte order | Every 16-bit field is big-endian (high byte first) |
| Mode after power-up | Active |
| Warm-up | Data is stable only about 30 s after waking from sleep |

| Pin | Name | Function |
|---|---|---|
| 1 | VCC | 5 V supply |
| 2 | GND | Ground |
| 3 | SET | High or open: running; low: sleep. Pulled up inside the sensor |
| 4 | RX | Sensor serial input (host TX) |
| 5 | TX | Sensor serial output (host RX) |
| 6 | RESET | Low resets the sensor. Pulled up inside the sensor |
| 7, 8 | NC | Leave unconnected |

## Operating modes

In **active** mode the sensor sends a data frame on its own. While the concentration is steady it sends one about every
2.3 s; when the concentration changes quickly it switches to a fast rate of one frame every 200 to 800 ms, faster at higher
concentrations. In **passive** mode it sends a frame only when the host asks for one. Commands switch between the modes and
put the sensor to sleep or wake it; the SET pin does the same as the sleep command.

```mermaid
stateDiagram-v2
    [*] --> Active: power-up
    Active --> Passive: 0xE1, data 0x00
    Passive --> Active: 0xE1, data 0x01
    Active --> Sleep: 0xE4, data 0x00 or SET low
    Passive --> Sleep: 0xE4, data 0x00 or SET low
    Sleep --> Active: 0xE4, data 0x01 or SET high
    note right of Active
        frame every ~2.3 s (stable)
        or every 200–800 ms (fast)
    end note
    note right of Passive
        frame only in answer to 0xE2
    end note
```

The manual does not say which mode the sensor returns to after wake-up; the diagram assumes the power-up default.

```mermaid
sequenceDiagram
    participant H as Host
    participant S as PMS5003
    Note over S: Active mode
    loop every 2.3 s, or 200–800 ms when changing fast
        S->>H: 32-byte data frame
    end
    H->>S: 0xE1 0x0000 (go passive)
    Note over S: Passive mode
    H->>S: 0xE2 (read)
    S->>H: 32-byte data frame
    H->>S: 0xE4 0x0000 (sleep)
    Note over S: Fan and laser off
    H->>S: 0xE4 0x0001 (wake)
    Note over H,S: wait about 30 s before using readings
```

## Data frame (sensor to host)

Every frame is 32 bytes long. The length field counts the bytes after itself: 13 data words plus the checksum, 2 × 13 + 2 =
28 (0x001C).

| Bytes | Field | Content |
|---|---|---|
| 0 | Start 1 | `0x42` |
| 1 | Start 2 | `0x4D` |
| 2–3 | Length | `0x001C` (28) |
| 4–5 | Data 1 | PM1.0, µg/m³, CF=1 (standard particle) |
| 6–7 | Data 2 | PM2.5, µg/m³, CF=1 (standard particle) |
| 8–9 | Data 3 | PM10, µg/m³, CF=1 (standard particle) |
| 10–11 | Data 4 | PM1.0, µg/m³, atmospheric environment |
| 12–13 | Data 5 | PM2.5, µg/m³, atmospheric environment |
| 14–15 | Data 6 | PM10, µg/m³, atmospheric environment |
| 16–17 | Data 7 | Particles > 0.3 µm per 0.1 L of air |
| 18–19 | Data 8 | Particles > 0.5 µm per 0.1 L |
| 20–21 | Data 9 | Particles > 1.0 µm per 0.1 L |
| 22–23 | Data 10 | Particles > 2.5 µm per 0.1 L |
| 24–25 | Data 11 | Particles > 5.0 µm per 0.1 L |
| 26–27 | Data 12 | Particles > 10 µm per 0.1 L |
| 28–29 | Data 13 | Reserved |
| 30–31 | Checksum | 16-bit sum of bytes 0–29 |

The manual recommends the CF=1 values for factory use. Its specification quotes accuracy for the CF=1 PM2.5 value (Data 2),
which is the field v17 and our driver read. The manual gives an effective range of 0 to 500 µg/m³ and says the output can
reach at least 1000 µg/m³.

## Commands (host to sensor)

A command is 7 bytes long:

| Byte | 0 | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|---|
| Field | `0x42` | `0x4D` | CMD | DATA high | DATA low | Check high | Check low |

The check field is the 16-bit sum of bytes 0 to 4.

| CMD | DATA low | Effect | Answer |
|---|---|---|---|
| `0xE2` | any | Read one frame (passive mode) | One 32-byte data frame |
| `0xE1` | `0x00` / `0x01` | Switch to passive / active mode | None stated |
| `0xE4` | `0x00` / `0x01` | Sleep / wake up | None stated |

DATA high is not used by these commands. The manual describes no answer to `0xE1` or `0xE4`; some PMS-family sensors are
known to answer with a short frame, so a host should resynchronise on the next `0x42 0x4D` rather than assume silence.

Worked example, all values hexadecimal:

| Command | Bytes |
|---|---|
| Read (passive) | `42 4D E2 00 00 01 71` |
| Passive mode | `42 4D E1 00 00 01 70` |
| Active mode | `42 4D E1 00 01 01 71` |
| Sleep | `42 4D E4 00 00 01 73` |
| Wake up | `42 4D E4 00 01 01 74` |

## Differences seen on the AC-M6-B01

These are observations from v17 and from the bench unit, not from the manual.

| Item | Manual | Seen on the purifier |
|---|---|---|
| Start byte 1 | Always `0x42` | `0x42`, `0x43` or `0x44`; v17 uses it to pick the sensor variant (`0x0801FBFC`) |
| Version / error bytes | Bytes 28–29 reserved | Not read by v17. The original `0x42` sensor sends `0x9A` in byte 28; the `0x43` sensor sends `0x80` |
| Data fields | All 13 words used | The `0x43` sensor (Air Purifier 4 generation) fills only PM2.5 and stops at 2300 |
| Data 4 | Atmospheric PM1.0 | On the original `0x42` sensor its meaning is unconfirmed |
| PM2.5 shown | Raw value | v17 corrects `0x42` sensors with a curve, see [DRIVER_PMS.md](DRIVER_PMS.md#v17-correction) |
| Commands | `0xE1`, `0xE2`, `0xE4` | v17 sends only `42 4D 59 00 01 00 E9` or `42 4D 59 00 00 00 E8` (`0x0801FFC2`, template at `0x08037E10`, three call sites in the mode handler), with a 500 ms transmit timeout |

Command `0x59` is not in this manual. Its effect is unknown; the three call sites suggest it is tied to the purifier's mode
(for example the sensor fan in sleep mode). Our driver does not send it; its only requests are the header-`0x43`
identity requests, see the open items in [DRIVER_PMS.md](DRIVER_PMS.md#open-items).
