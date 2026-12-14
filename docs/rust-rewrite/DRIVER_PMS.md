# Particulate sensor driver

The sensor uses 32-byte frames: a kind byte `0x42`, `0x43`, or `0x44`, then `0x4d`, a length field ending in `0x1c`, data words, and a big-endian checksum summing the first 30 bytes. PM2.5 is the big-endian word at bytes 6–7. This layout follows the public Plantower PMS frame format (summarised, with the commands, in [PMS5003_UART.md](PMS5003_UART.md); the Cubic protocol of the header-`0x43` sensor is in [PM2008M_UART.md](PM2008M_UART.md)); the v17 variant selection is at `0x0800E06E` and its frame parser at `0x0801FBFC`. The driver validates the header, length byte and checksum and slides one byte at a time after an invalid frame to recover framing.

`Reading` keeps all 13 data words of the frame. Its accessors name them after the Plantower manual (`PMS5003_UART.md`) and
return `None` for a value the sensor kind is not known to send, so that a missing value never reads as 0:

| Value | 0x42 | 0x43 | 0x44 |
|---|---|---|---|
| PM2.5 at CF=1 (`pm25`, the value v17 uses) and atmospheric (`pm25_atm`) | yes | yes (both equal) | yes |
| PM1.0 and PM10 at CF=1 (`pm1`, `pm10`), atmospheric PM10 (`pm10_atm`) | yes | no | yes |
| Atmospheric PM1.0 (`pm1_atm`) | no: word 3 holds another value (656 beside a PM1.0 of 14) | no | yes |
| Sensor fan speed (`fan_speed`, word 3, about 620 while running) | yes | no | no |
| Particle counts above 0.3 to 10 µm (`counts`) | yes | no | yes |
| Version and error bytes (`version`, `error`) | `0x9A`, 0 | `0x80`, 0 | as sent |

The `0x42` and `0x43` columns come from frames read on the bench unit on 2026-12-04. No `0x44` sensor has been seen, so that
column assumes the layout in the manual. Word 3 of the `0x42` sensor was identified as its fan speed on the bench: it rose
0 → 26 → 398 → 645 after power-up and fell to 0 while the fan was held still. Only PM2.5 is used by the controller and sent over the link for now. Which of
these values the link carries: PM1.0 and PM10 go out as 91:10 and 91:11, the sensor fan speed as 91:12 ([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md)).

USART6 receives on PA12 and transmits on PA11, which is used only for the header-`0x43` identity requests below. The receiver timestamps each validated raw frame. The 3H application applies the calibration below before publishing it to the controller. A five-second freshness tracker supplies Auto demand and `Telemetry::Air`; a stale or absent value is reported as no reading. Manual modes do not use PM demand.

## Header-0x42 calibration

Replaying synthetic H42 frames through the stock MCU parsers in mb3 0017, mb5 0023 and vb4 0027 gave the same
values in fixed mode and autodetection. The v17 routine at `0x0801FE28`–`0x0801FE98` returns 0 below 2 and
999 at or above 1000. Between those limits it truncates `(1 / (0.62 / raw - 0.0003)) × 0.38`.
The parser output can exceed 999. Those results describe the parser in emulation, before any display formatting.

The 3H Rust application preserves its existing calibration. `Reading::reported_pm25` keeps raw 0 and 1 and otherwise
computes `3800 × raw / (6200 + 3 × raw)` with integer division, capping only the result at 999. The low-end behavior
and output cap follow the owner's 2026-12-04 decision. The denominator also differs from the original parser.
Changing the curve requires a separate calibration decision because Auto thresholds, telemetry and display use this value.

| Raw | Stock parser | 3H Rust |
|---|---|---|
| 1 | 0 | 1 |
| 75 | 47 | 44 |
| 300 | 215 | 160 |
| 999 | 1185 | 412 |
| 1000 | 999 | 413 |

[Host tests](../../mcu/crates/drivers/pms/tests/frames.rs) keep these comparisons separate from the exhaustive
check of the Rust curve over all 16-bit inputs. Headers `0x43` and `0x44` bypass H42 calibration.

## Header-0x43 identity and calibration

The header-`0x43` sensor is a Cubic PM2008MZ. After power-up it streams Plantower-style frames, but it also answers the
Cubic request/answer protocol (`PM2008M_UART.md`). Its first Cubic request stops the stream for good; a 1 s low pulse on
PA15 brings it back. Neither the Cubic start command `0x0C` nor the Plantower active-mode command `0xE1` does. These are
bench results from 2026-12-04. The bench sensor answered the software version (`PM V3.01.1.01`), the serial number (five
words, matching its label) and the calibration coefficient (115, that is 1.15). Its answer to the full measurement request
`0x0B` carries no data, so PM1.0, PM10 and the counts stay unavailable on this kind.

When the first valid frame after start-up has header `0x43`, the PM task therefore:
1. sends the three read requests, waiting up to 500 ms for each answer;
2. drives PA15 low for 1 s and high again;
3. resumes the stream.

The identity goes to `pm::PM_IDENTITY`; its serial number is reported as MIIO 91:13. This runs once per start, and
the identity stays until the next restart. A sensor swapped while powered is followed frame by frame: its header
(`0x42` or `0x43`) sets the correction, the extra fields and the reported capabilities of each reading (checked on a
unit on 2026-12-11). The serial number and calibration of a `0x43` sensor fitted later are read only at the next start. No request that changes the sensor is ever sent.

Since the owner’s 2026-12-04 decision, the header-`0x43` value is reported with the
sensor's calibration divided out, `value · 100 / coefficient` truncated (2300 → 2000 at 1.15). v17 reports it as sent. A
coefficient that was not read, or one outside 70 to 150, leaves the value as sent.

The Renode `PmsModel` streams frames into USART6. `pm.robot` exercises telemetry, auto steps, invalid frames, stale readings, parser recovery, headers, manual mode and the door interlock under a flood. The checksum-ignored and stale-ignored mutants must be detected by their named tests. The model's period and byte pacing are placeholders.

Each reading carries the time at which its frame completed, and freshness is counted from that time, so a late consumer cannot
make an old reading look fresh. The control task takes a pending reading on every pass, whichever source woke it, so link traffic
cannot starve the sensor input. The sensor UART interrupt runs below the supervisor's interrupt executor (same priority as the
link UART): sensor traffic can change the requested speed only within the validated table and can never delay the door or stall
reaction.

The fan timer divides 56 MHz by an integer, so a speed can be generated a fraction of a hertz off (the fan model reports whole
hertz); `pm.robot` allows 1 Hz for running speeds and requires exactly 0 for a stopped clock.

## Review record

A design review plus one independent review (partial: it ran no embedded build or simulation, and did not audit every
simulation and documentation file). Its three findings were applied: readings are taken on every pass of the control task
(link RX could starve them), freshness uses the reception time, and the stopped-clock checks require exactly 0. A confirmation
pass (also partial) accepted those fixes and found one more, also applied: the wake-up deadline of the link service now includes
the 5 s refresh deadlines of `Status` and `Air`, so a refresh can no longer slip by a polling step (regression test in
`link-service`).

## Open items

- The reception time is taken when the sensor task has parsed the frame, not when its last byte reached the UART; time spent
  in the 128-byte receive buffer is not counted (bounded by how long thread mode can be kept busy).

- The Renode `PmsModel` does not answer Cubic requests and its frames default to header `0x42`, so the identity sequence
  is covered by host tests of the answer parser and by the bench, not by simulation.

- No simulation test holds the link receiver busy for seconds while the sensor reports (the starvation fix above is covered by
  reading the code, not by a test); Robot can only inject link bytes in bursts at one virtual instant.

- v17 sends seven-byte sensor commands at `0x0801FFC2` (three call sites): only command `0x59` with data 1 or 0, which the
  Plantower manual does not list; its effect is unknown. Apart from the header-`0x43` identity requests above, the driver
  sends no commands.
- PA15 is held high and pulsed low only by the header-`0x43` identity sequence; whether it is the sensor's SET or its supply is not known. PC10 is held high; its role is unknown. v17 drives both high at init (`0x080200C2`, `0x080200CC`) and also pulses PA15 (`0x08020070` low, `0x0802007E` high).
- Not implemented, traced 2026-12-04: v17 puts the sensor to sleep with PA15 (low `0x08020070`, high
  `0x0802007E`). A 2 s timer (`0x0800E074`, callback `0x0800DF4C`) runs a three-state cycle: after 150 ticks (300 s) awake,
  the sensor sleeps when config word +0x40 (`0x080184EA`, likely power or running) is 0, or word +0x44 (`0x08018A2C`, a
  mode) is 2, or flag `0x200145C8` is 0, unless flag `0x200353E8` is 1; asleep it wakes after 60 ticks (120 s) when +0x40
  is 1, else after 300 ticks (600 s); then 7 ticks (14 s) of warm-up before readings count again. What +0x40, mode value 2
  and the two flags mean must be settled before we copy it; until then our sensor is not put to sleep, as the fault and Auto paths
  assume.
- The five-second stale timeout and simulated frame period are placeholders pending WP-0.4. v17 keeps its last value on silence; reporting no reading after timeout is a deliberate difference that the owner may change.
- Auto steps use falling hysteresis; the supervisor applies a minimum change interval.
- Reception is interrupt-driven, not DMA; v17 uses DMA2 stream 1.

A missing valid PM reading for PM_STALE_MS (5 s placeholder) sets the PmSensor fault level; valid readings clear it. The Status fault bit reports the level. A `Fault{PmSensor}` event is sent only for a change after the first Status of a link establishment and may be coalesced or abandoned; see [the service 91 fault mask](LINK_SERVICE.md#service-91).

Auto uses falling-only hysteresis of 5 µg/m³ in the simulation table, a PLACEHOLDER pending WP-0.4. The remembered step resets on no reading and on an applied mode or power change.
