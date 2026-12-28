# Particulate sensors

All seven purifiers accept 32-byte H42, H43 and H44 frames at
9600 bit/s, 8N1. The [shared parser](../mcu/crates/drivers/pms/src/lib.rs)
recovers framing one byte at a time after a failed candidate.
The latest valid header selects the channels. Board wiring determines whether
the MCU can query an H43. The radio protocol determines which properties the
factory host can read.

| Profile | UART, RX/TX | H43 operation | PM2.5 property | Additional readings |
| --- | --- | --- | --- | --- |
| [3H](PINMAP_MB3.md) | USART6 PA12/PA11 | Query and resume | `3:6` | `91:10…15` |
| [Elite](PINMAP_MEB1.md) | USART2 PA3/PA2 | Receive | `3:4` | `91:10…12`, `91:14…15`, coarse index `3:8`, air band `3:9` |
| [4](PINMAP_MB5.md) | UART4 PC11/PC10 | Query and resume | `3:4` | `91:10…15` |
| [4 Pro](PINMAP_VB4.md) | USART2 PA3/PA2 | Query and resume | `3:4` | `91:10…15`, coarse index `3:8`, air band `3:9` |
| [Smartmi](PINMAP_ZA1.md) | UART4 PC11/PC10 | Receive | `3:6` | `91:10…12`, `91:14…15`, separate [gas sensor](DRIVER_TH.md#smartmi-gas-compensation) |
| [3C](PINMAP_MB4.md) and [revision A](PINMAP_MB4A.md) | USART2 PA3/PA2 | Receive | `3:4` | Numeric MIoT, simulation only |
| [4 Lite](PINMAP_RMB1.md) | USART1 PA10/PA9 | Receive | `3:4` | Numeric MIoT, simulation only |

Frame compatibility alone cannot establish electrical or mechanical compatibility.
The segment displays have no secondary bar. Auto still uses the index locally.

## Frame and freshness

H42, H43 and H44 name the first byte (`42`, `43` or `44` in hexadecimal).
The next byte is `4D`, followed by the length `00 1C`, 13 big-endian
words and a big-endian checksum equal to the sum of bytes 0–29. PM2.5 is
at bytes 6–7. The 3H and segment controllers check only the low length byte. The other
four profiles also require the high byte to be zero. The
[PMS5003 manual layout](PMS5003_UART.md) describes the baseline frame.
The header identifies a frame layout. It cannot prove the manufacturer or part number.

The [3H receiver](../mcu/crates/purifier-sensors/src/pm.rs) timestamps
a complete frame. On the four other OLED boards the [UART task](../mcu/apps/purifier/src/sensors/particles/buffered.rs)
timestamps each batch of up to 32 bytes before queuing it. The
[parser's caller](../mcu/apps/purifier/src/lib.rs) uses the time of the
batch containing the final byte. Queue delays cannot make it newer.
The [segment input loop](../mcu/apps/purifier/src/polled_inputs.rs) timestamps
both channels together when the checksum arrives.

All boards use [`Parser::push_measurement`](../mcu/crates/drivers/pms/src/lib.rs).
H42 and H43 require status zero before a frame can change the sensor type,
start identification or refresh either channel. This preserves the segment
receiver's conservative policy. The meaning of nonzero H43 status remains
unconfirmed. H44 uses that byte for layout selection. The raw parser retains
the status for diagnostics.

When a UART read returns an error, the OLED receiver discards an unfinished
frame or H43 identity reply. The last complete sample keeps its original
timestamp. The [buffered task](../mcu/apps/purifier/src/sensors/particles/buffered.rs)
queues errors in byte order so a pending prefix cannot join a later suffix.
[Host replay](../mcu/apps/purifier/tests/replay.rs) exercises two fragments
that would pass the checksum if joined.

The buffered driver in `embassy-stm32` 0.6.0 handles peripheral errors in
its interrupt handler without returning them from `read`. For such losses
the parser relies on framing and checksum alone. A matching checksum cannot
prove stream continuity.

The [shared lifetime](../mcu/crates/purifier-core/src/freshness.rs) is five
seconds. On OLED units the [tracker](../mcu/crates/purifier-runtime/src/fresh_readings.rs)
marks a missing or expired PM2.5 reading. Where the sensor is expected to
be awake, the controller reports bit 2 of `91:3`. A valid frame clears it.
The [coarse index](../mcu/crates/purifier-runtime/src/cycle.rs) has a
separate tracker with the same interval. A valid frame without an index
clears it immediately. Stored radio values cannot refresh the control mean,
the coarse minimum or the physical PM10 bar.

On Elite, 4, 4 Pro and Smartmi the [power schedule](../mcu/apps/purifier/src/outputs/particles.rs)
allows the controller to resubmit a previous valid sample with the current
time during sleep and the first 14 s after waking. On 4 and 4 Pro two
consecutive wake periods without a frame end that hold. The five-second
limit runs from the last submission, so it cannot bound the age of the
original UART measurement during a hold.

The [MIIO wire profiles](../mcu/crates/profiles/src/wire.rs) cap PM2.5 at
1000 µg/m³ for Elite, 4 and 4 Pro, and 600 for Smartmi. The 3H wire limit
is 600 until the host negotiates [service 91](MIIO_EXTENSIONS.md), then
1000. These are publication limits. The profiles below describe the
values supplied to [Auto control](AUTO_CURVE.md).

## H42 calibration

All boards share [one conversion](../mcu/crates/drivers/pms/src/lib.rs),
that of the originals. It truncates `3800 * raw / (6200 - 3 * raw)`, with the
floating-point results 40 → 24, 496 → 399 and 800 → 799, and gives 999 from 1000 on.

| Raw PM2.5 | 10 | 40 | 75 | 300 | 496 | 800 | 1000 and more |
|---|---:|---:|---:|---:|---:|---:|---:|
| µg/m³ | 6 | 24 | 47 | 215 | 399 | 799 | 999 |

Just below 1000 the curve goes past 999. The 3H and segment controllers
cap the result at 999 and preserve a raw 0 or 1. The other OLED controllers
convert both to zero and apply their publication limit on the wire.

## H43 identity and calibration

On 3H the [PM task](../mcu/apps/purifier/src/sensors/particles.rs) publishes the first
valid reading before attempting identification. If that first frame is H43,
it asks the [Cubic PM2008MZ](PM2008M_UART.md) for software version, serial
number and calibration, waiting up to 500 ms for each answer. The first
request stops the spontaneous frame stream on the observed sensor. A one-second
low pulse on PA15 restores it. Neither the Cubic start command nor the
Plantower active-mode command restored it on that unit.

Later H43 readings use `raw * 100 / coefficient`, truncated, when the
coefficient is in 70…150. At 115, a raw 2300 becomes 2000. A missing or
invalid coefficient leaves the raw value unchanged.

Another header changes how a frame is read at once. Three frames in a row
with it count as another sensor: the serial number and the coefficient of the
old one are dropped, and an H43 sensor is identified. This runs once per
change, also when the sensor does not answer. Exchanging one H43 sensor for
another while running goes unnoticed until a restart.

The 4 and 4 Pro ask the same three questions and take the coefficient out in
the same way. Their [receiver](../mcu/crates/product-inputs/src/particles.rs)
keeps the sensor awake for it and then holds its line low for 1.1 s. Elite, Smartmi, 3C and
4 Lite read H43 passively. They use the incoming PM2.5 without a calibration
reply. Sending a query would risk stopping the stream without a verified way
to restart it.

## Sensors of other models

The sensor fitted in a 4 Pro sends H44. The particle sensors of the 3H and
the 4 Pro fit each other mechanically and electrically: one 3H and one 4 Pro
with exchanged sensors both read theirs. With an H43 sensor the 4 Pro has no
coarse index, and its air band comes from PM2.5 alone.

## H44 secondary channel

[`CoarseIndex::from_frame`](../mcu/crates/purifier-sensors/src/pm.rs) follows
the Elite layout selector on **every** board, starting with the first valid H44 frame.
Offsets count from zero. When the low nibble of byte 29 is 1, the index is
`max(word_at_8 - raw_pm25, 0) * 13 / 20`, truncated. Otherwise the index comes
from bytes 10–11. Both paths clamp to 1…100. With raw PM2.5 of 20, word at
8 of 80 and word at 10 of 8, changing the selector from 0 to 1 raises the
index from 8 to 39. The same [Auto floor](AUTO_CURVE.md) then applies across
models, using each motor's speed table.

This is a control policy inferred from OEM behaviour. The reference 4 Pro
uses the direct word even for selector 1. The physical meanings of the two
words across sensor variants remain unconfirmed. Keep the index unitless.
With H44 the bar shows the index even when TVOC is available. If the
index disappears, a fresh TVOC reading takes precedence over H42 PM10. H44 PM2.5 retains the existing ranges of 1…600 on
Elite and at least 1 on Smartmi. Other controllers use raw H44 PM2.5.
The index always uses the raw pair before these limits, so a PM2.5 ceiling
cannot inflate the difference.

All five OLED boards answer [`91:15`](MIIO_EXTENSIONS.md#particle-readings)
while an index is fresh. Elite and 4 Pro retain the factory `3:8` property
and publish the higher of the fine and coarse bands as `3:9`.

## Additional fields

The five OLED boards use the generic `Reading` accessors for service 91.
`91:10` and `91:11` carry words 0 and 2. On H42 these are CF=1 concentrations
in µg/m³. H44 keeps the same mapping for compatibility. Its mass interpretation
is provisional. Only H42 supplies a qualified PM10 reading to the display.

| Reading | H42 | H43 | H44 |
| --- | --- | --- | --- |
| CF=1 PM2.5 and atmospheric PM2.5 | Both | Both equal | Both |
| CF=1 PM1.0, PM10 and atmospheric PM10 | Present | Absent | Assumed |
| Bytes 10–11 | Sensor fan speed | Unused | Direct index or unused, physical meaning uncertain |
| Six particle counts | Present | Absent | Assumed |
| Bytes 28–29 | Observed `9A 00` | Observed `80 00` | Version and error accessors |

On the 3H bench sensor, bytes 10–11 rose through 0, 26, 398 and 645 after
power-up, then fell to zero when its fan stopped. The OLED boards offer PM1.0, PM10 and sensor fan speed at `91:10`, `91:11` and
`91:12` when present and fresh, and the kind of sensor at `91:14`. The cached H43 serial at `91:13` survives PM expiry,
up to another kind of sensor.

On one real H44 sensor in a 3H, PM1.0 ≤ PM2.5 ≤ PM10 held in every sample, in
clean air and in a dense aerosol. The absolute accuracy was not measured. PM10
stopped at 600 µg/m³ there, although this firmware does not limit `91:11`.

## Reference behaviour and tests

The original 3H v17 also sends a seven-byte command `0x59`, which is
undocumented. The Rust application sends only the H43 identity requests. It keeps PC10 high and
pulses PA15 only during identification. The precise function of these lines
is unconfirmed. v17 also switches PA15 on a timer, after 150 two-second
ticks awake, with conditional sleep
intervals of 60 or 300 ticks and seven warm-up ticks. The Rust application
does not reproduce that duty cycle.

- [Frame tests](../mcu/crates/drivers/pms/tests/frames.rs) and
  [product vectors](../mcu/crates/product-inputs/tests/profiles.rs) cover
  the H42 conversion, H44 layouts and invalid frames.
- [The H44 scenario](../sim/cortexsim/tests/particles.rs) checks the MIIO
  reading on all five boards after a bad checksum and after the parser
  recovers from noise and a partial frame.
- [Cubic tests](../mcu/crates/drivers/pms/tests/cubic.rs) exercise reply
  parsing. The [3H PM simulation](../sim/cortexsim/tests/particles/frames.rs) covers
  streaming, recovery, expiry, door interlocks under load and the Cubic
  identity exchange.
- [Controller tests](../mcu/apps/purifier/tests/replay.rs) and
  [product simulations](../sim/cortexsim/tests/particles/particle_sensor.rs) exercise
  coarse-index classification and the UART-to-MIIO path.
- [Segment controller tests](../mcu/apps/purifier/tests/segmented.rs) and
  [ARM scenarios](../sim/cortexsim/tests/segmented.rs) switch between all
  three headers while observing the Auto command on both 3C revisions and 4 Lite.
