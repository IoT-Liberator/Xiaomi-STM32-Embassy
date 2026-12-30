# PMS5003 UART protocol

The [particulate driver](DRIVER_PMS.md) uses this frame layout on all eight
board profiles across seven purifiers. A compatible frame alone cannot identify the sensor, pinout
or meaning of each word. The tables here describe the Plantower PMS5003.
The [product-specific differences](#purifier-variants) explain how the
purifiers use that layout.

The reference is Plantower’s *PMS5003 series data manual*, V2.3, 2016-06-01, appendices I and II and the
pin and output sections.

## Interface

| Item | Value |
|---|---|
| Baud rate | 9600 bit/s |
| Format | 8 data bits, no parity, 1 stop bit |
| Logic level | 3.3 V TTL (low < 0.8 V, high > 2.7 V). The sensor itself needs 5 V for its fan |
| Byte order | Every 16-bit field is big-endian (high byte first) |
| Mode after power-up | Active |
| Warm-up | Data is stable only about 30 s after waking from sleep |

| Pin | Name | Function |
|---|---|---|
| 1 | VCC | 5 V supply |
| 2 | GND | Ground |
| 3 | SET | High or open for normal operation, low for sleep. Internal pull-up |
| 4 | RX | Sensor serial input (host TX) |
| 5 | TX | Sensor serial output (host RX) |
| 6 | RESET | Low resets the sensor. Pulled up inside the sensor |
| 7, 8 | NC | Leave unconnected |

## Operating modes

In **active** mode the sensor sends a data frame on its own. While the concentration is steady it sends one about every
2.3 s. When the concentration changes quickly it switches to a fast rate of one frame every 200 to 800 ms, faster at higher
concentrations. In **passive** mode it sends a frame only when the host asks for one. Commands switch between the modes and
put the sensor to sleep or wake it. The SET pin does the same as the sleep command.

```mermaid
stateDiagram-v2
    [*] --> Active: power-up
    Active --> Passive: 0xE1, data 0x00
    Passive --> Active: 0xE1, data 0x01
    Active --> Sleep: 0xE4, data 0x00 or SET low
    Passive --> Sleep: 0xE4, data 0x00 or SET low
    Sleep --> Active: 0xE4, data 0x01 or SET high
    note right of Active
        frame every 2.3 s (stable)
        or every 200–800 ms (fast)
    end note
    note right of Passive
        frame only in answer to 0xE2
    end note
```

The manual does not say which mode the sensor returns to after wake-up. The diagram assumes the power-up default.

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

Each 32-byte frame contains a two-byte header and a two-byte length, followed by 13 data words and the checksum.
The length counts the 28 bytes (`0x001C`) after the length field.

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
which all eight profiles read. The manual gives an effective range of 0 to 500 µg/m³ and says the output can
reach at least 1000 µg/m³.

## Commands (host to sensor)

Each command uses seven bytes.

| Byte | 0 | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|---|
| Field | `0x42` | `0x4D` | CMD | DATA high | DATA low | Check high | Check low |

The check field is the 16-bit sum of bytes 0 to 4.

| CMD | DATA low | Effect | Answer |
|---|---|---|---|
| `0xE2` | any | Read one frame (passive mode) | One 32-byte data frame |
| `0xE1` | `0x00` / `0x01` | Switch to passive / active mode | None stated |
| `0xE4` | `0x00` / `0x01` | Sleep / wake up | None stated |

DATA high is not used by these commands. The manual specifies no reply to `0xE1` or `0xE4`. The parser
can recover from intervening bytes by resynchronising on the next valid frame.

The table gives complete command frames in hexadecimal.

| Command | Bytes |
|---|---|
| Read (passive) | `42 4D E2 00 00 01 71` |
| Passive mode | `42 4D E1 00 00 01 70` |
| Active mode | `42 4D E1 00 01 01 71` |
| Sleep | `42 4D E4 00 00 01 73` |
| Wake up | `42 4D E4 00 01 01 74` |

## Purifier variants

| Field | Purifier behaviour |
| --- | --- |
| First byte | H42, H43 or H44 on every [purifier](DRIVER_PMS.md). The 3H v17 tells the variants apart. |
| PM2.5 | H42 readings are [converted](DRIVER_PMS.md#h42-calibration). The [3H H43 bench sensor](PM2008M_UART.md#pm2008mz-on-the-3h) repeated PM2.5 in both fields. The largest observed value was 2300 µg/m³. |
| Bytes 10–11 | The original 3H H42 sensor sends its fan speed here. On all seven purifiers, H44 uses these bytes as a [unitless coarse index](DRIVER_PMS.md#h44-secondary-channel) unless the selector is 1. |
| Bytes 28–29 | The 3H bench sensors sent `9A 00` (H42) and `80 00` (H43). All H44 receivers apply the Elite layout selector in the low nibble of byte 29. |
| Host commands | The shared driver sends [Cubic identity requests](PM2008M_UART.md) on an initial H43 frame or a [confirmed switch](DRIVER_PMS.md#h43-identity-and-calibration) to H43 on all eight profiles. H43 [Sleep and Wake](DRIVER_PMS.md#recovery-and-sleep) use the `43 4D` header and a different checksum. |

The original 3H v17 sends `42 4D 59 00 01 00 E9` and
`42 4D 59 00 00 00 E8` with a 500 ms transmit timeout, as part of its mode
handling. Command `0x59` is absent from the Plantower command
table and its effect remains unknown.
