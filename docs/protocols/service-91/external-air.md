# Cooperative Auto over the purifier UART · version 1

This contract connects the STM32 to a compatible ESP32 companion.
The [OLED exchange vectors](external-air-v1.tsv) pair one
request and its exact response per row, separated by a tab. Each field is
one complete printable line. Add CR on the wire. Use a fresh boot, an
armed link, Auto with the panel lit, local PM2.5 = 12 and no local
secondary channel. Run the trace within 30 seconds. The [3C and 4 Lite
scenarios](../../../sim/cortexsim/tests/segmented/air.rs) supply their own capacity
and display expectations.

## Activated carbon

Read `91:1` then check bit 1024 of `91:2` and policy 2 at `91:60`.
The setting describes the installed filter as declared by its owner.
The controller does not infer it from RFID, usage or the presence of a VOC sensor.
The [exchange vectors](activated-carbon.tsv) start with a fresh MCU. No external
sensor registration is required. Append CR to each line.

```text
down air_set 91 53 "010000000100000000"
result 91 53 0
down air_set 91 57 "01000000020000000200"
result 91 57 0
down get_properties 91 63
result 91 63 0 0
```

The last two command bytes are `02 00` for a particle-only filter and `02 01`
for activated carbon. A private session and a new transaction are required.
An ordinary SET of `91:63` returns `-4002`. Readback is numeric and
unsolicited reports are unchanged. The decoded [`91:58` reply](#reads-and-errors)
is 20 bytes long. An 8-byte session and transaction prefix precedes
12 bytes of transaction status.
If an ACK is lost, resolve the transaction with `91:58` and read `91:63`
again. Discard old responses on reconnect. An unavailable answer is unknown.
The setting survives a session change and returns to 1 after an MCU reset.

A companion can expose this on endpoint 1, cluster `0xFFF2FC00`, as nullable
boolean attribute 53 and timed CASE Administer command 11 with one boolean
at context tag 0. The command accepts a request for delivery. Only a fresh
matching readback confirms the choice. Never expose the private UART write.
Disabling gas demand leaves measurements, participation, filter hours and
the PM response unchanged.

## Ownership and negotiation

The ESP32 owns subscriptions, bindings, ACL checks, names and the mapping
from authorized endpoints to local opaque IDs. A subscription requires a
common authorized fabric. Multi-admin can supply independent subscriptions
on different fabrics. Never forward another fabric's names, identifiers
or observations. Only local physical sensor attributes may be published.
The effective values and source pages below are private to the local
controller pair. Keep them out of the Matter attribute store, cloud,
generic RPC forwarding, logs and shared caches. Remove the source on
revocation, before accepting another update. Purge queued observations
on removal, reboot and session replacement.

A legacy radio may use one PM2.5 binding and Favorite to emulate external
Auto. Keep that behavior on older pairings. When negotiating this protocol,
stop that loop before enabling participation.
The STM32 alone computes motor demand. Do not write mode, power, speed
or persistent settings to convey observations. Do not treat these writes
as a manual override. No observation authorizes particle UART diagnostics.

1. As in [service 91](README.md), wait for each MCU `get_down`,
   reply with one command, then send `ok` after the result. Probe
   `down get_properties 91 1` for `result 91 1 0 1`. Read 91:2 and test
   mask 256, independently of diagnostics mask 128. The companion parser
   accepts 0 through 65535 and stores an unsigned 32-bit mask. Ignore
   unknown bits. A missing bit leaves the link in its existing mode.
2. Send `down get_properties 91 50`. Expect
   `result 91 50 0 "010818303c3f01"`. The seven bytes are protocol
   version 1, eight external slots, 24 name bytes, 48 request bytes,
   60 response bytes, input channel mask 0x3f and transport revision 1.
   Read capacity from `91:50`. OLED boards offer eight slots. The 8 KiB
   segment boards offer three (`010318303c3f01`) through the numeric link.
   Their display remains local and rejects `91:59`. Never assume eight slots.
   Probe `down get_properties 91 60` separately before enabling participation.
   The reply `result 91 60 0 2` identifies Auto policy revision 2. It pairs
   overlapping same-source mass readings and admits TVOC by default.
   Older v1 firmware without this property required one joint observation
   for coarse and used external TVOC for display only. Do not infer the
   control policy from the transport version. A companion requiring revision
   2 must leave participation off on an unknown or missing revision.
   Existing companions that enable Auto without probing use the installed
   policy. The v1 exchange vectors remain unchanged.
3. Reserve the UART verbs `down air_set` and `down air_get` for a dedicated
   radio-internal queue. They use the normal MIIO property and result
   grammar. Never translate an ordinary LAN, cloud or Matter property
   request into one of these verbs. Never accept caller-supplied UART
   lines. The MCU rejects ordinary property writes to 91:51–59. The
   verbs separate the internal path from the existing generic RPC encoder.
   They cannot authenticate a compromised radio or physical serial sender.
   The companion must enforce access before enqueueing and again before
   sending. Do not enable this on a radio exposing a raw UART tunnel.
4. Open a new session, register sources, send fresh observations, then
   explicitly enable cooperative Auto. Only one transaction may be in
   flight. The MCU initiates no extra traffic for this extension.

## Encoding

Use exactly one property per command. Use a quoted ASCII hex string for
every SET and successful GET value. Integers are little-endian. A bare
field in the tables is u8. No padding or trailing data. The normal text
limits are 96 hex characters per SET and 120 per GET before quotes.
No fragment writes. Reject malformed or oversize values atomically.

Every SET starts with `session:u32 transaction:u32` (8 bytes). Sessions
and transactions start at 1. Increase the session on radio restart,
link renegotiation or transaction exhaustion. Use a strictly increasing
transaction within each session. Never wrap either number in place.
Retry only the most recent accepted transaction, byte-for-byte, with the
same property. A duplicate succeeds without refreshing any deadline or
restarting a presentation. Conflicting or older transactions are stale.
On an ambiguous timeout, check 91:58 directly before sending more.
The ESP32 must discard old replies, bypass all value caches and verify
the status, property, session and last committed transaction on each read.

| PIID | Private SET body after the 8-byte prefix |
| --- | --- |
| 51 | `id:u16 capabilities name...` registers or renames a source. ID 0 is reserved for local. Capability bits 0–5 follow the channel table. Name is the remaining 0–24 UTF-8 bytes, without control characters. Empty means unnamed. Remove before changing identity. |
| 52 | `id:u16 sequence:u16 age_ms:u32 remaining_ms:u32 valid null invalid values...`. Three disjoint masks select one or more advertised channels. Follow with one 16-bit value per valid bit in increasing channel order. Null and invalid bits have no payload. Omitted channels keep their own clocks. |
| 53 | `00` opens a strictly newer session at transaction 1. `01 id:u16` removes one source. `02` clears all external sources. `03 slot channel` selects one read position. `04` closes the session and clears external state. |
| 57 | `00` returns to local Auto. `01` enables external participation in Auto only. Separately, `02 00` disables the gas response for a particle-only replacement filter and `02 01` restores it. This RAM setting survives radio reconnects until controller reset. It does not enable cooperation or change Manual, Favorite, Off or Sleep. |
| 59 | OLED only. `00` cancels. `01` compares sources. `02` cycles through details. `03 id:u16` selects one source for 5 s. A request never wakes a panel or supersedes a protected screen. |

Read 91:58 with `down air_get 91 58` after probing to recover the last
session number. The MCU forgets all state on reboot. After a link loss
or reboot discard the old queue, probe again, read 91:58, start a new
session and rebuild only from authorized current readings. Never replay
a cached maximum. A new session starts disabled with no external data.
A panel reset, restore request, link disarm or update closes the session
and revokes its observations immediately. A probe arriving on the same
tick as a link timeout cannot restore the old session. A peer can disappear
without a final message. Remaining lifetimes are always enforced locally.

| Bit / channel | Quantity | Wire unit and range |
| --- | --- | --- |
| 0 | PM2.5 | u16 whole µg/m³ |
| 1 | PM1.0 | u16 whole µg/m³ |
| 2 | PM10 | u16 whole µg/m³ |
| 3 | TVOC | u16 ppb only |
| 4 | Temperature | i16 tenths of °C, details only |
| 5 | Relative humidity | u16 tenths of percent, 0–1000, details only |

Zero is valid. Convert only qualified units. Round to the nearest
representable unit before packing. Reject non-finite, negative mass,
out-of-range or incompatible data. Send invalid when a subscribed value
loses its unit qualification. Do not convert an index to a concentration.
Age is 0–3600000 ms at dispatch, remaining lifetime is 1–3600000 ms.
Deduct time spent waiting for a poll. Expiry is receipt plus remaining
lifetime. A newer sequence can repeat a reading. Per channel, a wrapping
u16 difference in 1–32767 is newer. A duplicate channel sequence under
a new transaction is stale. Never manufacture a new sequence for cached
data. Do not reuse a revoked ID in the same session.

Channel 6 is a **read-only internal** coarse index. The observation
protocol accepts no coarse index from a Matter source. For control,
PM10 and PM2.5 from the same source qualify while their individual
validity intervals overlap. Their acquisition times can differ.
The host can send independent reports with distinct sequences. Updating one never extends the other. The MCU computes
`clamp(floor(max(PM10 - PM2.5, 0) * 13 / 20), 1, 100)` within each source
before selecting the maximum. The derived reading carries the older age,
the shorter remaining lifetime and the PM2.5 sequence. Check both component
sequences for changes. A null, invalidation, withdrawal or expiry of either
component removes the contribution immediately.

For example, with 66-second lifetimes, PM2.5 of 20 at second 0 and PM10
of 80 at second 5 give 39. Updating PM2.5 to 30 at second 30 gives 32.
At second 71 the PM10 reading expires. PM2.5 remains valid until second 96.
A local H44 can instead supply a direct index. Its compatibility words
are insufficient evidence for physical mass. See [the sensor contract](../../drivers/sensors/particles.md).
Auto uses the [local curve and calibrated motor limits](../../apps/purifier/auto-curve.md).
PM1 and standalone PM10 never set speed. TVOC in ppb and a local VOC
index request speeds on independent scales. `91:56` channel 3 identifies
a gas demand, including a local index. It does not carry a concentration.
Only a native ppb reading enters the local slot for channel 3. See
[gas telemetry](README.md#local-gas-readings) for provenance.

## Reads and errors

Private GET replies for `91:54–56` and `91:58` start with
`session:u32 last_transaction:u32`. The `91:50` descriptor has no prefix.
Selection defaults to slot 0, channel 0. Slot 0 is local. External slots run
from 1 through the capacity in `91:50` (8 on OLED, 3 on segment profiles).
Select with 53 before reading a page. An ID is independent of its slot.
Reject a cached page after any transaction or session change. On 4 Lite
[local climate](../../drivers/sensors/climate.md#polling-and-recovery) uses whole degrees and
whole percent, scaled to tenths for this page. A failed sample withdraws
both fields, even if an earlier GET succeeded.

| PIID | Private GET body after the prefix |
| --- | --- |
| 54 | `slot channel id:u16 capabilities state sequence:u16 value:i32 age_ms:u32 remaining_ms:u32 name...`. A missing slot returns -4004. Name occupies the remainder. |
| 55 | `channel state id:u16 value:i32` for the effective selected pollutant, channels 0–3 or 6. ID identifies the winning source. |
| 56 | `state id:u16 channel rpm:u16` for the controlling Auto demand before the ramp and any direct factory motor override. This can differ from the source of the large digits. |
| 58 | `open enabled slot channel rejected:u32 last_error:i32` for private SETs admitted to the armed service. The last error is the most recent negative code or zero. |

States are 0 absent, 1 valid, 2 explicit null, 3 invalid and 4 expired.
Only state 1 carries a usable value. Ignore unavailable numeric fields.
A private SET returns 0 on acceptance, -4002 for a read-only property,
-4004 for unavailable, unarmed, unauthorized or full, -4005 for a malformed
value or unsupported channel, and -4006 for a stale session, transaction
or sequence. See the [ordinary GET and SET errors](../miio/properties.md#result-codes)
for each link. Bad framing can yield no reply. An unsupported
verb on older firmware can yield the normal MIIO command error. On any
failed negotiation leave local operation unchanged.

## Complete exchange example

Each line ends in CR. The following follows successful negotiation. Allow
other normal UART traffic between polls. The TSV continues the sequence
and includes a rejected ordinary SET.

```text
get_down
down air_set 91 53 "010000000100000000"
result 91 53 0
ok
get_down
down air_set 91 51 "0100000002000000010031414c505354554741"
result 91 51 0
ok
```

With local 12, ALPSTUGA 34 and a second source reporting 20 and 80,
91:55 selects PM2.5 = 34 from ID 1 and index 39 from ID 2. Removing
ID 2 clears its index. Removing ID 1 leaves the local reading. Standard
sensor properties and 91:10–17 stay local throughout.

## Selection, resources and verification

[Source state](../../../mcu/crates/external-air/src/lib.rs) keeps the last
accepted observation and sequence independently per source and channel.
A rename or capability edit cannot refresh a value. Removing a channel
also breaks a dependent pair. Restoring it requires a newer sequence.
External readings use the most recent valid sample without a time average.
The local Auto input keeps its existing one-minute filter. The display
uses current PM2.5. At equal concentrations or equal capped demands,
retain an eligible previous winner, otherwise prefer local and then
ascending slot order. Expiry takes priority over that preference.

The [demand selector](../../../mcu/crates/external-air/src/control.rs) uses
the local PM2.5 curve, the coarse floor and the independent gas curves.
The radio cannot supply speed tables or change gas thresholds.
The [OLED presentation](../../../mcu/crates/ui/src/panel/sources.rs) follows
the winning demand independently of the digits. See the [rendered
examples](../../gallery/walkthrough/README.md#cooperative-auto-and-source-inspection).

Run the [companion tests](../../../mcu/apps/purifier/tests/external_air.rs)
with `cargo test --locked -p purifier --test external_air` from `mcu/`.
The [CortexSim scenarios](../../../sim/cortexsim/tests/particles/external_air.rs)
exercise actual controller images with a synthetic UART peer, including
the TSV exchange. They cover peer loss, channel expiry, two-way sharing,
sensor replacement, protected screens and the eight-slot limit. No Matter
fabric, subscription, ACL or ESP32 radio task runs in those tests.

On mb4, mb4a and rmb1 the [packed source tests](../../../sim/cortexsim/tests/segmented/air.rs)
register three sources, reject a fourth with `-4004` and reuse a vacated
slot without inheriting the old observation. The load test fills all six
channels and 24 name bytes per slot, writes a curve, sends a 32-property
batch and checks the motor stop on contact opening. The segment panel
continues to show local PM2.5 even when an external source controls Auto.

[Polling](../../../mcu/apps/purifier/src/polling/mod.rs) keeps the three
sources and local history outside the state copied for each SET. The
[linker](../../../mcu/apps/purifier/segments.x) reserves 228 of the 8192 SRAM
bytes for 48 remapped vector words, the 32-byte radio DMA buffer and the
motor latch. The remaining 7964 bytes include all stack state. Recheck
stack writes on each linked image using `capacity_under_load`.

For a historical OLED size reference, the [0.9.5 development build](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/tree/605707d2d318ce8c4b71d20454ad30efc5388ad6)
produced the following [CI artifacts](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/actions/runs/52585407785).
Use `llvm-size -A` on each ELF. Flash counts sections in application flash
and the initializer for `.data`. Static RAM counts all sections in SRAM,
including `.reserved` or `.uninit`. The execution stack and transfer padding
are separate. The exact byte counts can vary with the build identifier.

| Profile | Flash bytes | Static RAM bytes | External slots |
| --- | ---: | ---: | ---: |
| 3H mb3 | 203192 | 36632 | 8 |
| Elite meb1 | 213268 | 30600 | 8 |
| 4 mb5 | 206120 | 29680 | 8 |
| 4 Pro vb4 | 206332 | 29680 | 8 |
| Smartmi za1 | 208556 | 31168 | 8 |

For a new OLED build, compare `llvm-size` with the stack write markers,
executed and sleeping cycle counts and motor supervisor intervals from
`full_registry_under_capture_and_contact_load`. The timing window includes
registration of eight sources, passive capture, page selection and a
sensor change. The contact trip follows that window. On 3C and 4 Lite,
the [numeric sessions](../../../sim/cortexsim/tests/segmented.rs) measure the
Cubic exchanges and external air traffic. The polled controllers keep their state on the stack.
A polled controller can execute continuously while waiting. Counts
describe the simulated core and the specific workload. A stack marker
records writes and cannot prove the maximum possible stack depth.
