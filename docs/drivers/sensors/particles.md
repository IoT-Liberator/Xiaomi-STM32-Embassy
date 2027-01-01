# Particulate sensors

The [shared driver](../../../mcu/crates/drivers/pms/src/driver.rs) accepts H42, H43
and H44 streams and runs the same Cubic identification sequence on all
seven purifiers. It uses UART at 9600 bit/s, 8N1. The
[board layer](../../../mcu/boards/purifier-boards/src/lib.rs) supplies the
available recovery pulse. A supply enable alone is insufficient to qualify
a recovery line. All eight profiles assume both UART directions for the
candidate. Pin configuration cannot establish a physical TX connection.

| Profile | MCU UART, TX/RX | GPIO fallback after H43 Wake | PM2.5 property | Additional readings |
| --- | --- | --- | --- | --- |
| [3H](../../boards/purifier/ac-m6-b01.md) | USART6 PA11/PA12 | PA15 low for 1 s, one bench sensor | `3:6` | `91:10…15` |
| [Elite](../../boards/purifier/meb1-board.md) | USART2 PA2/PA3 | None | `3:4` | `91:10…15`, coarse index `3:8`, air band `3:9` |
| [4](../../boards/purifier/mb5-board.md) | UART4 PC10/PC11 | PA15 low for 1.1 s, retained timing | `3:4` | `91:10…15` |
| [4 Pro](../../boards/purifier/ac-m15-sc-b01.md) | USART2 PA2/PA3 | PA1 low for 1.1 s, retained timing | `3:4` | `91:10…15`, coarse index `3:8`, air band `3:9` |
| [Smartmi](../../boards/purifier/za1-board.md) | UART4 PC10/PC11 | None | `3:6` | `91:10…15`, separate [gas sensor](climate.md#smartmi-gas-compensation) |
| [3C](../../boards/purifier/mb4-board.md) | USART2 PA2/PA3 | None | `3:4` | `91:10…15` |
| [3C revision A](../../boards/purifier/mb4a-board.md) | USART2 PA2/PA3 | None | `3:4` | `91:10…15` |
| [4 Lite](../../boards/purifier/rmb1-board.md) | USART1 PA9/PA10 | None | `3:4` | `91:10…15` |

Service 91 publishes the [available channels](../../protocols/service-91/README.md#particle-readings)
on all eight profiles, including the H43 serial after successful identification.
OLED boards also support [diagnostic snapshots and capture](../../protocols/service-91/particle-diagnostics.md).
The segment profiles send extension notifications only
after a [`91:1` probe](../../protocols/service-91/README.md#segment-panel-profiles).
The segment displays have no secondary bar. Auto still uses the index locally.
The two 3C revisions have separate board maps. Neither uses PA8 as a recovery
pulse. No unassigned 4 Lite output is driven for recovery.

## Frame and freshness

H42, H43 and H44 name the first byte (`42`, `43` or `44` in hexadecimal).
The next byte is `4D`, followed by the length `00 1C`, 13 big-endian
words and a big-endian checksum equal to the sum of bytes 0–29. PM2.5 is
at bytes 6–7. All profiles require both length bytes to match. The
[PMS5003 manual layout](pms5003-uart.md) describes the baseline frame.
The header identifies a frame layout. It cannot prove the manufacturer or part number.

On all five OLED profiles one [UART task](../../../mcu/apps/purifier/src/sensors/particles.rs)
owns RX and TX. It stamps batches of up to 32 bytes before queuing them,
including the batch containing the final checksum byte. Time in the queue
cannot renew a measurement. The [diagnostic monitor](../../../mcu/crates/particle-diagnostics/src/lib.rs)
can record bytes before parsing. The [service 91 diagnostic contract](../../protocols/service-91/particle-diagnostics.md)
distinguishes a raw capture from the last usable frame. Only passive
diagnostics are available over the current companion UART.
On the segment controllers the
[polling adapter](../../../mcu/apps/purifier/src/polling/particles.rs) timestamps
each byte at the UART read and offers one byte per TX register opportunity.
Both paths use the same frame and command state.

All boards use [`Parser::push_measurement`](../../../mcu/crates/drivers/pms/src/parser.rs).
H42 and H43 require status zero before a frame can change the sensor type,
start identification or refresh either channel. This preserves the segment
receiver's conservative policy. The meaning of nonzero H43 status remains
unconfirmed. H44 uses that byte for layout selection. The raw parser retains
the status for diagnostics.

When a UART read reports an error, the driver discards both incomplete
measurements and partial H43 replies. The last complete sample keeps its
original timestamp. The OLED task queues TX completions, RX batches and
errors in order so a pending prefix cannot join a later suffix.
[Host replay](../../../mcu/apps/purifier/tests/replay.rs) exercises two fragments
that would pass the checksum if joined.

The buffered driver in `embassy-stm32` 0.6.0 handles peripheral errors in
its interrupt handler without returning them from `read`. For such losses
the parser relies on framing and checksum alone. A matching checksum cannot
prove stream continuity.

The [shared lifetime](../../../mcu/crates/purifier-core/src/freshness.rs) is five
seconds. On OLED units the [tracker](../../../mcu/crates/purifier-runtime/src/fresh_readings.rs)
marks a missing or expired PM2.5 reading. Where the sensor is expected to
be awake, the controller reports bit 2 of `91:3`. A valid frame clears it.
The [coarse index](../../../mcu/crates/purifier-runtime/src/buffered.rs) has a
separate tracker with the same interval. A valid frame without an index
clears it immediately. Stored radio values cannot refresh the control mean,
the coarse minimum or the physical PM10 bar.

On Elite, 4, 4 Pro and Smartmi the [power schedule](../../../mcu/apps/purifier/src/outputs/particles.rs)
keeps the previous factory PM2.5 radio value during sleep and the first
14 s after waking. The service 91 measurement fields still expire after
five seconds. On 4 and 4 Pro two consecutive wake periods without a frame end
that hold. The controller masks silence during this interval. A held
report retains the original acquisition time and never updates the
tracker. As soon as frames are due, a sample already five seconds old
[expires immediately](../../../mcu/apps/purifier/tests/replay.rs) and silence
is reported until another valid frame arrives.

All eight profiles derive local particle values from the connected sensor
using the same driver. Auto and the display consume the same calibrated
local PM2.5 value before the radio encoder applies any model-specific limits.
For the OLED models, the [radio view](../../../mcu/crates/link-service/src/host_link/property_state.rs)
applies factory format rules first. The [wire encoder](../../../mcu/crates/miio-device/src/profile.rs)
then caps PM2.5 at 1000 µg/m³ for Elite, 4 and 4 Pro, and 600 for Smartmi.
The 3H wire limit is 600 until the host negotiates [service 91](../../protocols/service-91/README.md),
then 1000.

## H42 calibration

All boards share [one conversion](../../../mcu/crates/drivers/pms/src/lib.rs),
that of the originals. It truncates `3800 * raw / (6200 - 3 * raw)`, with the
floating-point results 40 → 24, 496 → 399 and 800 → 799, and gives 999 from 1000 on.

| Raw PM2.5 | 10 | 40 | 75 | 300 | 496 | 800 | 1000 and more |
|---|---:|---:|---:|---:|---:|---:|---:|
| µg/m³ | 6 | 24 | 47 | 215 | 399 | 799 | 999 |

The conversion exceeds 999 just below a raw reading of 1000. The shared
driver caps the result at 999 and preserves a raw 0 or 1 on every profile.
Elite, 4, 4 Pro and Smartmi retain the factory H42 encoding on the radio wire,
including the conversion of 1 to 0 and the model-specific ceiling.

## H43 identity and calibration

[Driver::push](../../../mcu/crates/drivers/pms/src/driver.rs) delivers the first
valid H43 reading with its raw PM2.5 before any UART request. On the next
poll [the command state machine](../../../mcu/crates/drivers/pms/src/control.rs)
offers one packet at a time. Each successful write starts a 500 ms interval
for the matching [Cubic](pm2008m-uart.md) reply. A failed write advances to
the next operation. The driver accepts measurements during the dialogue.

| Read | Request in hex | Required payload after the echoed command |
| --- | --- | --- |
| Version | `11 01 1E D0` | 13 printable ASCII bytes |
| Serial | `11 01 1F CF` | Five big-endian 16-bit words |
| Calibration | `11 01 07 E7` | One byte in 70…150 |

[Reply validation](../../../mcu/crates/drivers/pms/src/cubic.rs) checks the
`16` header, length, command, byte sum modulo 256 and payload. Invalid
or missing fields stay absent. Once a valid coefficient is known, later
frames use `raw * 100 / coefficient`, truncated. At 115 a raw 2300 becomes
2000. Without it PM2.5 stays raw. A serial reply can populate `91:13`
without extending the measurement's lifetime.

Each frame selects channels immediately. A different header or version
byte (offset 28) hides the prior identity and calibration on that frame.
Three consecutive usable frames with the new signature confirm a swap,
clear the old identity and trigger one new exchange if the format is H43.
Changing only H44's layout selector cannot trigger a swap. Two H43 units
with indistinguishable signatures need explicit re-identification or
a restart. Silence alone does not trigger a new round of queries.

### Recovery and sleep

After all three questions, even without replies, the driver sends
`43 4D E4 00 01 01 75` once. It observes the stream for 1.1 s, allowing a
nominal one-second frame interval plus transfer and scheduling time.
Only a valid subsequent measurement confirms streaming. A successful write
or command reply alone does not. If none arrives, a configured board gets
one low pulse of the duration above, including the control-pass margin
on 4 and 4 Pro. The board reports the falling edge after writing the pin.
The driver counts from that edge so input handling and interrupts before
the write cannot shorten the pulse. One extra tick covers the partially
elapsed millisecond. Holding the line low does not restart the timer.
The driver then allows another 1.1 s after release.
Without a pulse or without a subsequent frame, the driver reports
`Silent` and continues receiving. Normal measurements can resume passively.
The sample lifetime continues from the last checksum byte throughout.

Where the [power schedule](../../../mcu/apps/purifier/src/outputs/particles.rs)
suspends a known H43 sensor, the driver offers Sleep
(`43 4D E4 00 00 01 74`) before releasing the line and Wake when the
schedule enables it again. The 3H sensor runs continuously outside recovery.
An active diagnostic temporarily takes ownership of the stream. Its bytes
cannot refresh Auto or the UI. On return, known H42 and H43 formats have
a UART Wake command. Other formats resume passive reception.

**Evidence boundary.** H43 E4 Sleep and Wake are protocol assumptions.
One PM2008MZ V3 on a 3H stopped streaming after its first identity request.
A one-second PA15 pulse restored it. Neither Cubic `0C` nor Plantower `E1`
restored that unit. The effect of H43 E4 after `11` requests still needs
bench qualification. On a board without a qualified pulse, a sensor that
stops streaming and ignores E4 may need external recovery.

The observed `11 02 0B 07 DB` request repeatedly returned `16 02 0B 07 D6`.
Its valid checksum covers a single data byte. This provides no evidence
for the PM2008M-M manual's 52-byte measurement payload on the tested unit.
The PM2005-family request `11 02 0B 01 E1` is untested on the PM2008MZ.
The automatic driver sends neither measurement request.

## Sensors of other models

The sensor fitted in a 4 Pro sends H44. A 3H and a 4 Pro exchanged sensors
and both appeared to receive measurements. The exchange did not qualify
Cubic recovery on the 4 Pro or compatibility across revisions. With an H43 sensor the 4 Pro has no
coarse index, and its air band comes from PM2.5 alone.

## H44 secondary channel

[`CoarseIndex::from_frame`](../../../mcu/crates/drivers/pms/src/channels.rs) follows
the Elite layout selector on **every** board, starting with the first valid H44 frame.
Offsets count from zero. When the low nibble of byte 29 is 1, the index is
`max(word_at_8 - raw_pm25, 0) * 13 / 20`, truncated. Otherwise the index comes
from bytes 10–11. Both paths clamp to 1…100. With raw PM2.5 of 20, word at
8 of 80 and word at 10 of 8, changing the selector from 0 to 1 raises the
index from 8 to 39. The same [Auto floor](../../apps/purifier/auto-curve.md) then applies across
models, using each motor's speed table.

This is a control policy inferred from OEM behaviour. The reference 4 Pro
uses the direct word even for selector 1. The physical meanings of the two
words across sensor variants remain unconfirmed. Keep the index unitless.
The [local bar](../../apps/purifier/oled.md#main-screen) prefers the H44 index, then a
fresh gas index, H42 PM10 and PM2.5. When gas drives Auto, the
[TVOC demand bar](../../gallery/walkthrough/sensors.md#gas-readings-and-auto) takes priority.
External demand can also select a different bar.
The shared driver retains raw H44 PM2.5. The factory radio encoding bounds
H44 PM2.5 to 1…600 on Elite and applies a floor of 1 on Smartmi before its
600 ceiling. The index always uses the raw pair.

All eight profiles answer [`91:15`](../../protocols/service-91/README.md#particle-readings)
while an index is fresh. Elite and 4 Pro retain the factory `3:8` property
and publish the higher of the fine and coarse bands as `3:9`.

## Additional fields

The [channel description](../../../mcu/crates/drivers/pms/src/channels.rs)
separates physical measurements from the [reporting contract](../../../mcu/crates/product-inputs/src/particles.rs).
A zero is valid on a supported channel. Nonzero words alone cannot establish
a channel's physical meaning. All eight profiles use the generic `Reading` accessors for service 91.
`91:10` and `91:11` carry words 0 and 2. On H42 these are CF=1 concentrations
in µg/m³. H44 keeps the same mapping for compatibility. Its mass interpretation
is provisional. Only H42 supplies a qualified PM10 reading to the display.

| Reading | H42 | H43 | H44 |
| --- | --- | --- | --- |
| PM2.5 | Word 1 | Word 1, repeated at word 4 on the observed unit | Word 1 |
| CF=1 PM1.0 and PM10 | Present | Unconfirmed | Compatibility words only |
| Bytes 10–11 | Sensor fan speed | Unused | Direct index or unused, physical meaning uncertain |
| Six particle counts | Present | Unconfirmed | Unconfirmed |
| Bytes 28–29 | Observed `9A 00` | Observed `80 00` | Version and error accessors |

On the 3H bench sensor, bytes 10–11 rose through 0, 26, 398 and 645 after
power-up, then fell to zero when its fan stopped. Each profile offers fresh PM1.0, PM10 and sensor fan speed at `91:10`,
`91:11` and `91:12` when the format supplies those fields, and the sensor
kind at `91:14`. On all eight profiles the H43 serial at `91:13` survives PM
expiry while the signature still matches. The [segment UART tests](../../../sim/cortexsim/tests/segmented/air.rs)
check the serial alongside the stale PM fault.

On one real H44 sensor in a 3H, PM1.0 ≤ PM2.5 ≤ PM10 held in every sample, in
clean air and in a dense aerosol. The absolute accuracy was not measured. PM10
stopped at 600 µg/m³ there, although this firmware does not limit `91:11`.

## Reference behaviour and tests

The original 3H v17 also sends a seven-byte command `0x59`, which is
undocumented. The Rust application omits that opcode. The 3H keeps
PC10 high and reserves PA15 for recovery. The precise function of these
lines is unconfirmed. v17 also switches PA15 on a timer, after 150 two-second
ticks awake, with conditional sleep
intervals of 60 or 300 ticks and seven warm-up ticks. The Rust application
does not reproduce that duty cycle.

- [Frame tests](../../../mcu/crates/drivers/pms/tests/frames.rs) and
  [product vectors](../../../mcu/crates/product-inputs/tests/profiles.rs) cover
  the H42 conversion, H44 layouts and invalid frames.
- [The H44 scenario](../../../sim/cortexsim/tests/particles.rs) checks the MIIO
  reading on all five OLED boards after a bad checksum and after the parser
  recovers from noise and a partial frame.
- [Cubic tests](../../../mcu/crates/drivers/pms/tests/cubic.rs) exercise reply
  parsing. [Session tests](../../../mcu/crates/drivers/pms/tests/session.rs)
  cover concurrent measurements, partial identity, E4, recovery, replacements
  and diagnostic arbitration. [Runtime tests](../../../mcu/crates/purifier-runtime/tests/particles.rs)
  connect acquisition timing to expiry. The [3H PM simulation](../../../sim/cortexsim/tests/particles/frames.rs) covers
  streaming, recovery, expiry, door interlocks under load and the Cubic
  identity exchange.
- [Controller tests](../../../mcu/apps/purifier/tests/replay.rs),
  [shared conversion and framing tests](../../../mcu/apps/purifier/tests/particle_parity.rs) and
  [product simulations](../../../sim/cortexsim/tests/particles/particle_sensor.rs) exercise
  coarse-index classification and the UART-to-MIIO path.
- [Segment controller tests](../../../mcu/apps/purifier/tests/segmented.rs) and
  [ARM scenarios](../../../sim/cortexsim/tests/segmented.rs) switch between all
  three headers while observing the Auto command on both 3C revisions and 4 Lite.

## Evidence by board

The OEM column describes observations in bounded emulator runs. All
candidate profiles attempt the same three identity requests and UART Wake.
The [scripted UART peer](../../../sim/cortexsim/tests/harness/particle_uart.rs)
varies replies, continued measurements and GPIO response independently.
A lack of bytes in one window cannot establish that the transmitter is absent.

| Board and OEM | OEM observations | Open physical question |
| --- | --- | --- |
| [3H 0017](../../boards/purifier/ac-m6-b01.md#particle-uart-evidence) | H44 mode transitions produced opcode 0x59 | Meaning of 0x59, PC10 role and E4 after Cubic on the tested H43 |
| [Elite 0057](../../boards/purifier/meb1-board.md#buses-and-panel) | PA2 multiplexed, transmitter disabled, injected H43 changes not reflected | PA2 connector route and response when TE is enabled |
| [4 0023](../../boards/purifier/mb5-board.md#particle-uart-evidence) | UART4 configured both ways | TX route and PA15 recovery with the fitted sensor |
| [4 Pro 0027](../../boards/purifier/ac-m15-sc-b01.md#particle-uart-evidence) | USART2 configured both ways | PA1 recovery after the sensor exchange |
| [Smartmi 0021](../../boards/purifier/za1-board.md#particle-uart-evidence) | UART4 configured both ways, injected H43 changes not reflected | Physical TX and effect of E4 |
| [3C 0006](../../boards/purifier/mb4-board.md#particle-uart-evidence) | E4 prepared, transfer source reused, no complete E4 on simulated TX | DMA timing and electrical role of PA8 |
| [3C 0012](../../boards/purifier/mb4a-board.md#particle-uart-evidence) | PA8 edges about 21 ms apart, no TX in the probe | Physical TX route and revision-specific control |
| [4 Lite 0058](../../boards/purifier/rmb1-board.md#particle-uart-evidence) | No observed control edge after startup on PA1, PA5, PA7 or PB0 | Whether a separate control line exists |

The [register probe](../../../sim/cortexsim/examples/check_elf/checks.rs) checks
both UART directions after initialization on the five OLED profiles.
The [polled UART](../../../mcu/boards/stm32f0-wiring/peripherals/uart.rs) sets TE and RE
on the three segment profiles. Commands use a retained buffer and each
pass tests the transmit register once. Both 3C profiles hold PA8 high.
The 4 Lite profile leaves unassigned power controls untouched.
No installation, update or restore path follows from this evidence.
