# Particle sensor diagnostics over MIIO LAN

[Service 91](README.md) · [Rust client](../../../tools/sensor/src/main.rs) · [Diagnostic session](../../../mcu/crates/particle-diagnostics/src/lib.rs) · [Wire format](../../../mcu/crates/particle-diagnostics/src/wire.rs) · [Sensor driver](../../drivers/sensors/particles.md)

The five OLED profiles expose the same diagnostic session. Read the last
accepted frame or record the particle UART before the production decoder
sees it. The sensor task remains the only UART owner. The 3C and 4 Lite
boards have 8 KiB SRAM and omit the capture buffer and diagnostic properties.

**The [examined ESP32 revision](#companion-evidence-and-dependencies) supports passive diagnostics only.** Its UART carries
no evidence of the RPC origin. The MCU rejects raw writes, identification,
Wake, resynchronization, recovery pulses and resume requests from that link.
Ordinary automatic sensor operation continues. A service probe, a capability
bit and an authenticated LAN datagram do not authorize a raw transmission.

**Every admitted SET has a side effect on that companion revision.** This
includes starting a passive capture, selecting each page, aborting, and
even requests subsequently rejected by the MCU. The companion cancels its
external Auto override and starts or refreshes 30 minutes of manual priority.
Use `status`, `frame` and `stats` for GET-only inspection. The local MCU
Auto curve, motor supervision and interlocks remain independent.

## Read and record

Build on the host from the repository root. Supply the 32 hexadecimal
digits of the LAN token through protected standard input, with an optional
final newline. Keep credentials and captures out of the checkout, shell
history and shared logs. The client refuses terminal input for the token.
Set `MIIO_ADDR` to one literal IPv4 address, optionally followed by
`:port`. The default UDP port is 54321. There is no network scan.

```sh
cargo build --locked --release --manifest-path tools/sensor/Cargo.toml
sensor=tools/sensor/target/release/sensor
export MIIO_ADDR=192.0.2.1
"$sensor" status < "$private_token_file"
"$sensor" frame  < "$private_token_file"
"$sensor" stats  < "$private_token_file"
umask 077
"$sensor" capture --duration 10s < "$private_token_file" > "$private_capture_file"
```

The example address is reserved for documentation. The client writes one
JSON object per line. A capture contains status records, gap markers and
complete UART records with the operation ID, absolute byte offset, direction,
MCU time in ms, length and hex data. Treat real sensor identities and
responses as private. Use only synthetic records for public regression
fixtures. Keep raw RX bytes even when no checksum or header matches.

1. Read `status` for the latest ID, ring capacity, phase and advertised
   controls. Read `stats` for sensor state, errors and age. A successful
   GET alone says nothing about sample freshness.
2. Run `frame` for the full valid 32-byte measurement. A false validity
   flag means no accepted frame since startup. Compare its sequence and
   timestamp with a later read to check streaming.
3. For H42, compare the CF=1 words with the compatibility properties and
   the reported sensor fan word. For H43, check the version, serial and
   calibration exchanges in a capture spanning detection. A measurement
   remains usable even with no identification reply. The PM2008MZ V3
   evidence establishes PM2.5 only. For H44, use `capture --duration 60s`
   to compare offsets 6, 8, 10, 28 and 29 over time. Decode the [two layouts](../../drivers/sensors/particles.md#h44-secondary-channel)
   separately. Compare the numeric compatibility word with `91:11` and
   the unitless Auto and OLED index with `91:15`.
4. After an interrupted request, check `status` first. Use `read 7` to
   export the retained transaction with ID 7 again from its earliest
   available record, or `abort 7` to request cancellation. Both can issue
   SETs. A newer operation replaces the buffer. A gap, stale operation,
   malformed fragment, timeout or failed operation returns nonzero.
   An interrupted client never automatically resends a UART command.

### Capacity and time

The [capture ring](../../../mcu/crates/particle-diagnostics/src/capture.rs) holds
4096 bytes including six bytes of metadata per record. Sixty 32-byte records
need 2280 bytes. Shorter records and unrelated traffic consume more
space. The oldest whole records are evicted first. Selecting an offset
acknowledges the preceding bytes. The loss counter counts evicted bytes
that were still unacknowledged. The earliest available offset can advance
even with a zero loss counter. Use one reader per unit. Two readers share
the same selection cursor. The client detects stale positions and IDs.

The examined companion has 64 replay entries shared by all peers. A unique request
occupies an entry for up to 121 one-second clock ticks. A full table returns
RPC error `-32000`. The [client](../../../tools/sensor/src/lan.rs) spaces its own
traffic across these windows. Other clients and earlier invocations share
the device budget. A full 2280-byte capture needs 50 fragments and at least
100 RPCs for selection and retrieval. The client drains incrementally,
including after recording has stopped. A 60 s capture can take several
minutes to export. The MCU never waits for the reader. A high-rate stream
can exceed both the ring and LAN capacity.

Passive recording coalesces consecutive RX batches up to 32 bytes while
gaps are at most 2 ms. A gap, another event, a full record or the end of
the window seals the record. Its timestamp is the time of the last input
batch. An active query preserves the original I/O batches. Neither mode
can reconstruct timing within a hardware batch. TX time marks a completed write. Control
events carry their observation time. All times are milliseconds modulo
2³². Use wrapping differences within a window. An IRQ error handled
entirely by the buffered UART driver cannot appear in the monitor's
reported error count. A failed transfer can leave the number of bytes
actually emitted unknown.

## Version 1 contract

GET `91:1` returns the existing service version 1. GET `91:2` bit 7
(mask 128) announces the diagnostic subprotocol. Check the version
again in `91:40`. Each diagnostic operation uses one property per RPC,
one quoted hex string, two digits per byte and little-endian integers
inside that string. Raw sensor bytes retain their original order.
The [MIIO layer](../../../mcu/crates/miio-device/src/device/service91_hex.rs)
retains at most 96 text bytes on SET and emits at most 120 on GET.
A malformed or incomplete write returns `-4005`. An unavailable diagnostic
read returns `-4004`. No diagnostic property generates a change report.

| Property | Access | Binary payload in field order |
| --- | --- | --- |
| 91:40 | GET | Version u8, capability flags u8, max command bytes u8 (41), max fragment bytes u8 (46), ring size u16, last ID u32 |
| 91:41 | GET | ID u32, phase u8, operation u8, result flags u8, first available offset u32, total bytes u32, lost bytes u32, remaining phase time in ms u32 |
| 91:42 | GET | Valid u8, sequence u32, acquisition time u32, 32 original bytes including header, length, all 13 words and checksum |
| 91:43 | SET | Positive ID u32, operation u8, window in ms u16, optional UART bytes |
| 91:44 | GET | ID u32, actual offset u32, total bytes u32, payload length u8, fragment flags u8, up to 46 payload bytes |
| 91:45 | SET | ID u32, action u8, absolute byte offset u32 |
| 91:46 | GET | Ten u32 counters or fields, then sensor state u8 |

- Capability bits 0, 1 and 2 mean passive recording available, trusted
  temporary local grant available, and board recovery pulse available.
  The examined radio always lacks bit 1.
- Phases 0 through 7 are idle, pending, receiving, complete, timeout,
  overflow, failed and recovering. A SET acknowledges acceptance only.
  Poll `91:41` for progress. Result bits 0, 1 and 2 track TX completion,
  RX activity in the receiving window and a valid production measurement.
  RX activity alone does not establish a valid command response. Inspect
  the bytes and their timing. During recovery a new measurement is the
  evidence of resumed streaming.
- The capture stream consists of direction u8 (0 RX, 1 TX, 2 control),
  time u32, size u8 and that many bytes. Control codes 0 through 4 mean
  off, on, reported UART error, TX failure and missed RX data. Fragments
  may split any record, including its header. A 56-byte answer needs at
  least two fragments. Flag bit 0 means the selected start has been
  evicted. Resume at the returned first whole record and mark a gap.
  Bit 1 indicates more bytes. Check ID, absolute offset, available total
  and exact length before appending. Never join across a gap.
- Action 0 selects a fragment. A repeated GET leaves the cursor fixed.
  Action 1 requests abort with offset zero. Only the current ID is
  accepted. IDs increase within an MCU boot. An identical retry of the
  current request leaves the original operation in progress or retained.
  Do not reuse session data after restart. A reboot clears the ID history.
- Statistics are valid frames, checksum failures, invalid lengths,
  resynchronizations, reported UART errors, lost capture bytes, overflow
  events, last sample age (0xffffffff when absent), missed RX data and TX
  failures. Sensor states 0 through 7 are listening, identifying, waking,
  recovering, streaming, silent, sleeping and suspended.

These synthetic requests start a 10 s passive capture with ID 7, read its
status, select offset 46 and retrieve the second fragment. Issue the SET
only when the prior ID is smaller, and select the offset only once the
reported total has reached it.

```json
{"id":101,"method":"set_properties","params":[{"siid":91,"piid":43,"value":"07000000001027"}]}
{"id":102,"method":"get_properties","params":[{"siid":91,"piid":41}]}
{"id":103,"method":"set_properties","params":[{"siid":91,"piid":45,"value":"07000000002e000000"}]}
{"id":104,"method":"get_properties","params":[{"siid":91,"piid":44}]}
```

### Active operations

| Operation | CLI | Window | Body |
| --- | --- | --- | --- |
| 0 | `capture --duration 10s` | 1–60000 ms | Empty |
| 1 | `query --hex 11011ED0 --timeout 1500ms` | 1–60000 ms | 1–41 bytes |
| 2 | `wake` | Zero | Empty |
| 3 | `identify` | Zero | Empty |
| 4 | `resync` | Zero | Empty |
| 5 | `pulse` | Zero | Empty |
| 6 | `recover` | Zero | Empty |

Operations 1–6 are for a trusted local endpoint or host simulation only.
The CLI checks the grant before issuing a SET. The controller checks
[origin independently](../../../mcu/crates/link-service/src/host_link/write_service91.rs).
There is no unlock property, alternate port selector, pin selector or
memory interface. The operation must yield to power policy, updates and
the driver's outstanding writes. Raw bytes are captured outside the
measurement parser during a query. After the window, resume the production
receiver and verify recovery separately. Client disconnection cannot be
observed on this stateless UART. Expiry and explicit abort bound the session.

For a **synthetic authorized endpoint**, compare `11020B07DB` before and
after `11011ED0` using separate transaction IDs. Preserve the observed
short reply `16020B07D6` as five bytes even if a different variant is
expected to produce 56. Treat `11020B01E1` as a PM2005 lead and
`434DE400010175` as a proposed H43 Wake. Neither establishes behavior
of a physical PM2008MZ. The production driver does not run exploratory
queries. Read the [Cubic evidence](../../drivers/sensors/pm2008m-uart.md) first.

## Companion evidence and dependencies

The ESP32 source examined was
[revision f5c303e](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/tree/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062).

- The [RPC dispatcher](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062/main/xiaomi_rpc.cpp#L75-L205)
  admits reads and writes from LAN and cloud through the same property
  path. Its tracked ticket waits up to 5 s. A successful GET is read
  back from the cache by service and property. The caller must correlate
  both the RPC ID and the diagnostic fields. A SET reaching admission
  invokes [manual priority](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062/main/purifier_automation.cpp#L111-L118).
- The [companion map](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062/main/miot_map_3h.c#L493-L510)
  delegates service 91 validation to the MCU. The UART
  [limits](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062/main/miot_protocol.h#L8-L28)
  include 511 bytes per line before CR, 127 bytes per JSON value including
  quotes, eight properties per batch, 64 cache entries, 4 s per request
  and 2 s quarantine after an expired write. A 120-digit GET needs 122
  lexical bytes. A 96-digit SET needs 98. The host can track up to 15
  properties per LAN RPC, but only the first text value reaches the
  controller's SET buffer. Use singleton operations.
- The [LAN adapter](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062/main/miio_lan.cpp#L142-L206)
  checks the device ID, datagram authentication and time. An exact repeat
  of the last datagram can return its cached reply. Older repeated reads
  can execute again and older repeated writes can return `-32001`.
  [Replay policy](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062/main/xiaomi_policy.c#L98-L120)
  is independent of the MCU operation ID.
- Enabling active operations requires a companion change that authenticates
  and explicitly authorizes one local request with a short expiry, binds
  authorization to its operation bytes and ID, and conveys that fact to the
  MCU outside ordinary properties. Cloud, Matter, unauthenticated RPC and
  normal UART writes must remain unable to create this grant. A second
  companion change should exempt diagnostics from manual control priority.
  Passive observations can expose sensor identifiers wherever ordinary
  service 91 reads are forwarded.

### Reproducible tests

Run `cargo test --locked --manifest-path tools/sensor/Cargo.toml` for
a companion wire vector, authenticated reply correlation, authorization
refusal, fragment reassembly and a synthetic 60-frame window. Run
`cargo test -p miio-device --locked` from `mcu/` for the exact UART
text limits, unavailable results and mixed-batch rejection.

[Host application tests](../../../mcu/apps/purifier/tests/particle_diagnostics.rs)
exercise the complete controller link. The [CortexSim radio scenarios](../../../sim/cortexsim/tests/particles/diagnostics.rs)
check the installed application path. A [separate ARM probe](../../../sim/cortexsim/firmware/particle-diagnostics/README.md)
exercises temporary active sessions entirely in SRAM. These tests run
without radio credentials or a physical device.

A separate host experiment connected the Rust CLI over loopback UDP to
the companion's host wire codec, RPC dispatcher, tracked UART queue, map
and cache. A synchronous test harness exchanged lines with the Rust
purifier application and injected synthetic H44 batches. All five OLED
selectors returned status, frame, stats and a two-frame capture. Each
profile refused all six active operations through both LAN and cloud
dispatcher paths. The loop used synthetic time and credentials and replaced
the socket task, unrelated radio services and physical sensor I/O. It
establishes host interoperability only. It does not establish Wi-Fi,
cloud service, Matter, physical timing or device qualification.

## Controller footprint and timing

### Segment display controllers

The [STM32F0 memory map](../../../mcu/apps/purifier/segments.x) reserves 228 B
of 8 KiB SRAM for the vector table (192 B), radio DMA buffer (32 B)
and motor latch (4 B). The [stack probe](../../../sim/cortexsim/tests/segmented.rs)
starts above those reservations. It measures writes in the paths exercised.
It cannot establish worst-case stack use.

An intermediate 4 Lite transfer (SHA-256
`b28b5551da89bf86bff8aff48aa42b2f89bbe29e43af78767d9c075e788380c7`)
used 54,300 B of flash before padding. In the [combined workload](../../../sim/cortexsim/tests/segmented/air.rs)
three external sources each supplied a 24-byte name and six channels.
A contact opening overlapped a 32-property request. The deepest observed
stack write reached 7,496 B below the top of SRAM, leaving 468 B untouched.
Repeat the probe for each build. This measurement applies only to that
transfer and workload.

The 4,096-byte capture ring alone exceeds that space. Both 3C revisions
and 4 Lite omit `91:40–46`. They retain the common particle driver,
[local readings, three external sources, Identify and curve tuning](../../apps/purifier/README.md#segment-display-controllers).
The [20 ms deadline](../../apps/purifier/motor-deadlines.md) on these boards needs a
working interrupt path. They remain restricted to simulation.

### Earlier diagnostic measurements

The following measurements use [release builds of the measured source](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/tree/55e472fe20daf0ba736d0600dc48d654d3336064)
with rustc 1.99.1. The embedded build identifier can affect code size.
Use `llvm-size` on each ELF. Flash here means text plus initialized data,
excluding any package padding. Static RAM is initialized data plus BSS.
The [stack probe](../../../sim/cortexsim/tests/harness/particle_uart.rs)
fills the region between the paired ELF's stack markers before starting
the packed OLED application. At that revision the segment probe filled
SRAM above a four-byte execution marker. The segment memory map has since
changed.

| Profile | Flash B | Static RAM B | Deepest stack write B | Untouched B |
| --- | ---: | ---: | ---: | ---: |
| 3H mb3 | 201268 | 34360 | 12524 | 215244 |
| Elite meb1 | 211960 | 27600 | 14804 | 219740 |
| 4 mb5 | 209668 | 26928 | 14604 | 7612 |
| 4 Pro vb4 | 210216 | 26928 | 14604 | 7612 |
| Smartmi za1 | 211712 | 28312 | 14844 | 22372 |
| 3C mb4 | 41856 | 0 | 7484 | 704 |
| 3C mb4a | 41840 | 0 | 7484 | 704 |
| 4 Lite rmb1 | 42724 | 0 | 7484 | 704 |

The [passive recording test](../../../sim/cortexsim/tests/particles/diagnostics.rs)
measures stack writes on OLED. Unwritten allocations, matching data and
untested paths can hide additional usage.

The five simulated OLED hosts observed 45 of 45 capture SET replies
by their first 20 ms sample after dispatch. The wait for a radio poll
is measured separately. In the scripted contact tests during sensor
traffic, all eight profiles stopped drive by the first 1 ms observation.
The physical motor cutoff, UART wiring and timing on real controllers
require separate qualification.
