# MIIO extensions

[Purifier product selectors](../../products/purifier/README.md) · [External observations](external-air.md) · [Particle diagnostics](particle-diagnostics.md)

**Service 91** lets a compatible host inspect the MCU, read local sensors,
operate the panel and supply external observations. [Probe the service](#2-probe-and-reconnect)
on each connection, then read the [capability mask](#capability-bits).
The installed sensors and current readings determine which values are available.

See [the UART session](../miio/README.md) for line framing and timing,
[standard properties](../miio/properties.md) for factory controls and
[the OLED gallery](../../gallery/walkthrough/README.md) for the corresponding screens.

## Applicability

The [eight profiles](../../apps/purifier/README.md) share one extension vocabulary.
The matrix lists the base mask with curves available, before adding live
sensor flags. Slots count external sources in addition to the local sensor.
The [synthetic radio tests](../../../mcu/apps/purifier/tests/miio/service91.rs)
exercise both application adapters on every row.

| Product | Selector | Base mask | Slots | Image CRC source | Local gas | Panel |
|---|---|---:|---:|---|---|---|
| 3H | mb3 | 4067 | 8 | Valid slot header | — | OLED |
| Elite | meb1 | 4067 | 8 | Application | Optional | OLED |
| 4 | mb5 | 4067 | 8 | Application | — | OLED |
| 4 Pro | vb4 | 4067 | 8 | Application | — | OLED |
| Smartmi | za1 | 4067 | 8 | Application | Index or native if supplied | OLED |
| 3C | mb4 | 3906 | 3 | Padded application | — | Segments |
| 3C | mb4a | 3906 | 3 | Padded application | — | Segments |
| 4 Lite | rmb1 | 3906 | 3 | Padded application | — | Segments |

**R** is GET, **W** is SET and **N** is a change notification after the probe.
A missing reading returns `-4004`. Events and properties have separate
namespaces. A valid zero is a reading.

| Property | Access | Meaning and conditions |
|---|---|---|
| `91:1` | R | Version 1. Arms unsolicited extension traffic |
| `91:2` | R | [Current capability bits](#capability-bits) |
| `91:3` | R N | [Fault mask](#faults-and-identity) for motor, sensors and storage |
| `91:4` | R | Length and CRC-32 of the running image when available |
| `91:5` | R | Compiled application version and build on every profile |
| `91:6` | R | MCU identifier where the hardware adapter supplies one |
| `91:7` | R | [Reset cause and retained stop information](#last-stop) |
| `91:10–11` | R N | [PM1.0 and PM10 words](#particle-readings) on H42 and H44. The H44 interpretation is provisional |
| `91:12` | R | Fan word from the H42 particle sensor |
| `91:13` | R | Cubic serial number after successful identification |
| `91:14` | R | Detected frame header, H42, H43 or H44 |
| `91:15` | R | Fresh H44 coarse index, 1…100, unitless |
| `91:16–17` | R | [Native or estimated local TVOC](#local-gas-readings) in ppb, with distinct provenance |
| `91:20` | W | [Pairing page or timer](#4-pairing-and-window-timer) on OLED |
| `91:21` | W | [Identify](#4a-identify) for up to 600 s. Zero cancels |
| `91:30` | R N | [Curve state](#5-curves-and-conditional-settings) including generation |
| `91:31–33` | W | Curve replacement, conditional mode and conditional settings. Manual mode requires a manual speed table |
| `91:40–42, 44, 46` | R | [Particle diagnostics](particle-diagnostics.md) on OLED. Query each property alone |
| `91:43, 45` | W | Diagnostic operation or capture control. Active UART operations require separate authorization |
| `91:50` | R | Read alone after probing for [external capacity and protocol limits](external-air.md) |
| `91:51–53, 57, 59` | W | Private `air_set` for registration, samples, session control, policy and OLED source pages |
| `91:54–56, 58` | R | Private `air_get` for individual sources, effective readings, dominant demand and status |
| `91:60` | R | [Auto policy revision 2](external-air.md#ownership-and-negotiation) |
| `91:62` | Via `range_get` | [Numeric domain](#numeric-domains) of one GET or SET operation after probing |
| `91:63` | R | [Activated-carbon setting](external-air.md#activated-carbon) read back from Auto. 1 with carbon, 0 without |
| `event_occured 91 1` | Event | [Request commissioning](#6-panel-requests) on OLED |

`91:22` is unassigned. The [private air session](external-air.md) requires
a negotiated companion. Ordinary SETs to `91:50–59` and ordinary reads of
private pages return `-4004`. A successful probe never authorizes raw UART writes.

### Segment panel profiles

The [numeric link](../../../mcu/apps/purifier/src/miio/numeric/mod.rs) keeps the
same sensor and domain rules. MCU ID (`91:6`) is unavailable because the
pinned STM32F0 simulation models flash size without a validated UID.
`91:4` becomes available after a background scan. `91:7` reports reset
cause only. Among the three segment panels only 4 Lite has a climate sensor.

These boards have no local gas sensor, pairing page, diagnostic capture
buffer or source browser. A pairing or diagnostic write returns `-4003`.
A private request to display sources returns `-4004`. The panel keeps its
local readings. Identify blinks three dashes and requests one key tone.

The [report plan](../../../mcu/apps/purifier/src/miio/numeric/telemetry.rs)
allows extension notifications even when 4 Lite suppresses factory traffic
offline. Each timely `down` reply renews the probe for 3 s. Expiry closes
the air session. Read `91:1` again to resume reports and open a fresh session
before registering sources. See the [segment exchange](../miio/README.md#segment-panel-exchange).

## 1. Wire format

Use the usual CR-terminated MIIO lines. On the wire, `91:2` becomes
`91 2`. A GET result contains service, property, status and a value on
success. A SET result omits the value. The following two independent
exchanges read the base capability mask and a clear fault mask, then
request three seconds of identify feedback on an OLED profile.

```text
get_down
down get_properties 91 2 91 3
result 91 2 0 4067 91 3 0 0
ok

get_down
down set_properties 91 21 3
result 91 21 0
ok
```

### Result codes and payload limits

| Code | Meaning |
|---:|---|
| 0 | Accepted or value follows |
| -4001 | Unknown service 91 GET, including unassigned `91:22` and an ordinary GET of `91:62`. [Segment profiles](../miio/properties.md#3c-and-4-lite) keep their factory codes for other services |
| -4002 | Read-only property on SET |
| -4003 | Unknown SET or unsupported operation |
| -4004 | Missing reading, unavailable state or GET of a write-only property |
| -4005 | Invalid type, format, range or QR capacity |
| -4006 | Stale generation, revision or starting state. This includes a conditional start during a contact or motor inhibit |

The [line parser](../../../mcu/crates/miio-device/src/line.rs) retains only the
first quoted SET value in a batch. Send text writes separately. The retained
value can hold 96 bytes excluding quotes. A service 91 text write requires
the entire value to fit.

## 2. Probe and reconnect

After startup and after accepting a new `model` announcement, the host can
probe with this exchange. Each line ends in CR.

```text
get_down
down get_properties 91 1
result 91 1 0 1
ok
```

A GET reply that includes `91:1` arms the MCU. If a batch exhausts the
reply buffer before that field, the buffered adapter returns the complete
entries that fit. The numeric adapter rejects an oversized reply with
`-5001`. Neither case establishes a session. Send the probe on its own.

A host receiving an unsupported
version, a negative result, `error` or no reply should continue with the
[ordinary MIIO profile](../miio/properties.md). The stock 3H v17 MCU returns
`result 91 1 -4001`. Direct GET and SET requests are parsed even before the
probe. The [private air session](external-air.md) requires a successful probe.
Unsolicited extension reports and commissioning requests go only to an
extended host.

The terminating CR of a `down` reply sets the time of receipt. A bare `ok`,
`error` or empty line leaves the pending poll and its deadlines unchanged.
A synchronized host with no command to deliver should return `down none`,
including while it resolves a missing result. See the [OLED receive path](../../../mcu/crates/miio-device/src/device/receive.rs)
and the [numeric session](../../../mcu/crates/miot-session/src/session.rs).
After 3 s
without a reply to `get_down`, the MCU disarms extension reports and cancels
Identify and any pairing display, even for direct requests before the probe.
At exactly 3 s the previous extension session has already expired.
Only a successful `91:1` probe can rearm reports. A fresh Identify
request starts its own timer, while a late `down none` cannot extend
the previous pattern. OLED profiles restart their identity sequence
only if the previous host had armed extension reports.
After an MCU reset no host counts as extended. On reconnect the host can
resend the remaining window duration, network state and progress.

OLED notifications use separate `properties_changed` lines at least 200 ms apart.
Only available values are included. An acknowledged value normally stays quiet
until it changes. PM1.0 and PM10 are announced again after reconnection, a
sensor change or a gap in availability. Every accepted `91:31` write also
requests a curve report. Loss of a reading never sends a fabricated zero.
Check `91:3` and refresh `91:2` if a sensor becomes stale.

## 3. Service 91 properties

### Capability bits

The [shared access rules](../../../mcu/crates/miio-device/src/service91/access.rs)
classify each PIID for both the [buffered link](../../../mcu/crates/link-service/src/host_link/property_state.rs)
and the [numeric link](../../../mcu/apps/purifier/src/miio/numeric/mod.rs).
The numeric GET encoder [`read_extension`](../../../mcu/apps/purifier/src/miio/numeric/service91.rs)
checks access before reading a value.
Each adapter supplies the handlers it runs. The mask adds curve readiness,
current particle words and identified serial. The same catalogue selects
the [numeric domains](../../../mcu/crates/miio-device/src/profile/ranges.rs)
and the four report addresses. The numeric adapter encodes these directly
to avoid constructing the buffered property snapshot on an 8 KiB MCU.

A direct GET can reveal a capability before probing. The probe opens
notifications, range queries and private air verbs. It does not enable
missing handlers. A controller without a pairing page can still identify
itself audibly. It cannot request a commissioning window. See the
[handler substitutions](../../../mcu/crates/miio-device/tests/service91_access.rs)
and [radio exchanges](../../../mcu/apps/purifier/tests/miio/service91.rs).

With a ready curve and no sensor fields the OLED
value is **4067** (1 + 2 + 32 + 64 + 128 + 256 + 512 + 1024 + 2048) and the segment value is **3906**.

| Mask value | Meaning | Availability |
|---:|---|---|
| 1 | Pairing display | OLED only, subject to the available pages |
| 2 | Curve commands `91:31` and `91:32` supported | All eight profiles once the speed table is ready. Earlier writes return `-4003`. |
| 4 | PM1.0 or PM10 available | Fresh H42 or H44 frame |
| 8 | Particle sensor fan reading | Fresh H42 frame |
| 16 | Particle sensor serial | Identified H43 sensor |
| 32 | Timer-only pairing window | OLED only |
| 64 | Identify | All eight profiles |
| 128 | [Particle diagnostics](particle-diagnostics.md) | All five OLED profiles, independent of sensor presence and TX permission |
| 256 | [External measurements](external-air.md) | All eight profiles. Read `91:50` for capacity. The bit alone never enables participation. |
| 512 | [Numeric domains](#numeric-domains) | One GET or SET domain per negotiated request. All eight profiles. |
| 1024 | Activated-carbon readback | All eight profiles. Independent of gas sensor, RFID and active bindings. |
| 2048 | [Custom Bézier response](../../apps/purifier/auto-curve.md#custom-response) | All eight profiles once the speed table is ready. Together with bit 2, permits selector 2 for `91:31` only. |

Typical masks on OLED and segment panels respectively are 4079 and 3918 for
H42, 4083 and 3922 for an identified H43, and 4071 and 3910 for H44. A stale sample removes the reading-dependent
flags. A cached serial is hidden as soon as the frame header or version byte differs from the
identified sensor. A confirmed replacement or MCU restart clears the old identity.

### Particle readings

H42, H43 and H44 refer to the first UART header byte (`42`, `43` or `44` hex).
All eight profiles export [sensor words 0 and 2](../../../mcu/crates/drivers/pms/src/lib.rs)
as `91:10` and `91:11`. H42 supplies CF=1 PM1.0 and PM10 in µg/m³. H44
retains the mapping for compatibility, with a provisional mass interpretation.
H42 also supplies word 3 as the sensor fan
reading in the sensor's own units. The purifier's main motor has a separate [RPM property](../miio/properties.md).
On H43 the [identity exchange](../../drivers/sensors/pm2008m-uart.md) supplies five 16-bit words,
encoded for `91:13` as 20 quoted lower-case hex digits in big-endian word order.

`91:14` names the header byte. It has no value before the first valid frame,
then survives silence and changes on the first valid frame of another kind.
Three consecutive frames with a new header or version confirm a replacement for H43 identification.
A different header immediately hides the H43 serial. The measurement
fields `91:10`, `91:11`, `91:12` and `91:15` expire five seconds after
the last valid frame, including during scheduled sleep and warm-up. On
the polled UART the same cutoff applies to GET, `range_get` and pending
notifications. At expiry a report omits the stale fields even if it leaves
during an idle slot or immediately after `down none`. A valid
frame without a measurement also makes that field unavailable. Some factory
PM2.5 properties keep their last reading through the
[scheduled hold](../../drivers/sensors/particles.md#frame-and-freshness).

All eight profiles return the [H44 index](../../drivers/sensors/particles.md#h44-secondary-channel) on
`91:15`. A different header or five seconds without a valid frame makes
the value unavailable (`-4004`), even during a radio hold. This read-only
extension adds no notifications and leaves the `91:2` bit mask unchanged.

The [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062/main/matter_runtime.cpp#L435-L459)
uses `91:11` for the numeric PM10 measurement in Matter. The H44 selector
never changes that field. For PM2.5 = 20, word at offset 8 = 80 and word
at offset 10 = 8, `91:11` stays 80. Selector 1 gives index 39 and three
lit segments. Selector 0 gives index 8 and one lit segment. This describes
the wire contract. The absolute accuracy of H44 PM10 is unverified.

Elite and 4 Pro can supply
a **unitless** coarse-particle index on `3:8` and a band on `3:9`. Smartmi's
gas reading is a separate property, `3:1`. None of these is a PM10 concentration.

On 3H the ordinary `3:6` PM2.5 ceiling rises from 600 to 1000 µg/m³ for
an extended host. Elite, 4 and 4 Pro cap `3:4` at 1000 and Smartmi caps
`3:6` at 600. The [MIIO adapter](../../../mcu/crates/link-service/src/host_link/property_state.rs)
also preserves the factory H42 encoding outside 3H, the H44 range of 1–600
on Elite and the H44 minimum of 1 on Smartmi. These encodings affect only
radio values. Local PM2.5 comes from the same
[decoder and calibration](../../drivers/sensors/particles.md) on every board.

### Numeric domains

After a successful `91:1` probe, check bit 512 in `91:2`. Answer one MCU
`get_down` poll with `down range_get 91 62 <siid> <piid> <op>`. Use 0 for
the GET domain or 1 for the SET domain. The MCU reads the current property
view without applying a SET, selecting a cursor or adding periodic traffic.
Use the private verb even for a GET. An ordinary property read of `91:62`
does not select a domain.

Each line ends in CR. This example queries 4 Pro with a fresh H44 reading.

```text
get_down
down range_get 91 62 3 4 0
result 91 62 0 "1,3,4,0,0,1000,1,0"
ok
get_down
down range_get 91 62 3 4 1
result 91 62 -4003
ok
```

The quoted fields are version, SIID, PIID, operation, inclusive minimum,
inclusive maximum, step and decimals. Match the first four fields before
using a result. Divide the three scaled integers by 10 raised to the
decimal count (0 through 6). Bounds are signed 32-bit numbers. The step
is positive. The property retains its original type and units. For
example, `-300,1000,1,1` represents −30 to 100 °C in tenths. A domain
describes encoding and resolution. It does not guarantee that a sensor can
produce every value or that a motor can run at every accepted setpoint.

| Reply code | Meaning |
|---|---|
| `-4003` | No numeric domain for that operation, including an unsupported field or a nonuniform set |
| `-4004` | No active negotiation or a required reading or prerequisite is unavailable |
| `-4005` | Invalid arguments, address syntax or operation |

Discard the cached domain on reconnection or a relevant change to the sensor,
settings or tag. Reprobe after session loss. Keep GET and SET separate even
when they have the same limits. The [OLED resolver](../../../mcu/crates/miio-device/src/profile/ranges.rs)
and [segment resolver](../../../mcu/apps/purifier/src/miio/numeric/range.rs) list the
supported fields. PM2.5 is read-only on every profile.

A cached RFID identity alone never permits a filter adjustment or reset.
After loss of the reader, the SET domain for used hours returns `-4004`
until a new scan succeeds. In the V17 dialect a partial scan can supply
the UID at `14:1`.
Changing wear at `9:2` requires a readable counter for that same tag
since the last door opening. Until then its SET domain returns `-4004`
and the actual write returns `-4002`.

Both adapters use [the same service 91 domains](../../../mcu/crates/miio-device/src/profile/ranges.rs).
GET domains are 0…65535 for the particle words at `91:10–12` and 1…100 for
the unitless index at `91:15`. An H43 can report PM2.5 while all four
domains return `-4004`. Expiry has the same effect. A valid zero retains
its domain. The only SET domain on this service is `91:21` at 0…600 s.
Every other service 91 domain query returns `-4003`, including `91:16–17`
and `91:60`. Read gas values and the policy revision with ordinary GET.

| Profile | PM2.5 | H42 | H43 | H44 |
|---|---|---:|---:|---:|
| 3H | `3:6` | 0–999 | 0–1000 | 0–600 |
| Elite | `3:4` | 0–1000 | 0–1000 | 1–600 |
| 4 and 4 Pro | `3:4` | 0–1000 | 0–1000 | 0–1000 |
| Smartmi | `3:6` | 0–600 | 0–600 | 1–600 |
| 3C, both revisions, and 4 Lite | `3:4` | 0–999 | 0–65535 | 0–65535 |

The last row reflects unsigned 16-bit words on the wire. H42 on the
mapped OLED profiles uses the original nonlinear conversion before the
wire limit. On 3H the stock ceiling of 600 still applies before the probe.

### Faults and identity

[The fault mask](../../../mcu/crates/link-service/src/modes_and_faults.rs) combines independent
conditions. Bit 0 indicates stall backoff, bit 1 a latched motor stop, bit 2
stale PM data and bit 3 stale [temperature or humidity](../../drivers/sensors/climate.md).
Climate and particle samples have a 5 s freshness limit. Some OLED profiles
[retain radio readings](../../drivers/sensors/particles.md#frame-and-freshness) during scheduled
sleep and warm-up. Bit 5 indicates a settings EEPROM fault. Door and grille
states are separate. On segment boards the supervisor uses zero retries,
so a stall latches directly without backoff. Both 3C profiles omit bit 3.
Invalid preferences or failed EEPROM transfers can set bit 5 independently
of the [filter record](../../drivers/storage/eeprom.md#3c-and-4-lite).

| Property | Quoted result | Source |
|---|---|---|
| `91:4` | `"<decimal length>,<8 hex digits>"` | 3H: from the running [slot](../../firmware/image-formats.md). Others: the program in the [transfer file](../../firmware/image-formats.md) with its padding, without the checksums of the file |
| `91:5` | `"<major>.<minor>.<patch>+<8 hex digits>"` | Compiled workspace version with the first eight digits of the commit. The build identifier is zero when tracked files have changed or Git cannot supply the commit |
| `91:6` | 24 lower-case hex digits | 96-bit MCU ID on OLED profiles only |

The [board identity adapter](../../../mcu/boards/purifier-boards/src/boot/identity.rs)
supplies the running image identity according to the loader contract.
The [3H slot reader](../../../mcu/boards/purifier-boards/src/boot/slot_identity.rs) checks that
the stored length fits the slot and the CRC is nonzero. It returns these
header fields without recalculating the CRC. The [distribution envelope](../../firmware/signing.md)
stays on the radio for MSIG v2. Earlier in-slot signature metadata cannot
override the compiled application version. A host can compare
`91:4` and `91:5` after an [update](../../firmware/update-entry.md) of the controller.

Both [UART input paths](../../../mcu/apps/purifier/src/miio/mod.rs) answer
`down get_properties 91 5` before and after the service probe. The
[version selector](../../../mcu/crates/link-service/src/firmware_version.rs)
supplies the four fields to the [identity encoder](../../../mcu/crates/miio-device/src/service91.rs).
The [exchange test](../../../mcu/apps/purifier/tests/miio.rs) checks the exact
reply on each profile. The factory `mcu_version` handshake remains separate.

### Last stop

`91:7` is read-only. OLED profiles return `"<cause>,<step>,<stop>"`.
The cause describes the current start. Step and stop describe the previous run.
3C and 4 Lite report `"<cause>,-,-"` from [reset flags](../../../mcu/apps/purifier/src/runtime/cooperative/boot.rs).
They retain a motor latch separately.

| Field | Values |
|---|---|
| Cause | 0 power or reset pin, 1 software, 3 watchdog |
| Step | What began last: 0 the start, 1 input, 2 keys, 3 control, 4 host line, 5 storage and tag, 6 climate sensor, 7 display, 8 idle |
| Stop | 0 none noted, 1 panic, 2 fault, 3 motor deadline, 4 no answer from the host (older firmware), 5 ended for an update of the controller |

Stop 5 says that the run ended for an update, not whether the update succeeded.
All five OLED profiles retain the [diagnostic note](../../apps/purifier/fault-stop.md#after-a-stop-on-the-five-oled-profiles)
across a warm restart. The 3H discards its SRAM history after power loss
or brownout. On the other four profiles the last note can survive loss
of main power if the backup domain stays powered. [Cold reset rules](../../firmware/boot-attempt.md)
for the motor latch and late stops are separate. A stopped controller
cannot answer until it restarts.

### Local gas readings

Poll `down get_properties 91 16 91 17` after negotiation. Both fields are
read-only and never generate spontaneous traffic. No new capability bit
is required. Each is unavailable (`-4004`) on a missing or expired sample.
A zero native reading is valid. Only the local [gas driver](../../drivers/sensors/climate.md#optional-gas-measurements)
can supply these fields. Never feed an effective or bound value back to a peer.

| UART result | Meaning for the companion |
|---|---|
| `result 91 16 0 0 91 17 -4004` | Native TVOC is zero ppb. |
| `result 91 16 -4004 91 17 0 1500` | Only an index is available. Its response is equivalent to 1500 ppb. |
| `result 91 16 -4004 91 17 -4004` | Neither is available. Withdraw stale values. |

The companion may publish 91:16 on a local Matter TVOC concentration
endpoint in ppb. Keep 91:17 explicitly labelled as estimated, separate
from sensor measurements and excluded from Binding feedback. The MCU
does not configure Matter endpoints. Poll both fields together, bypass
stale caches and never infer gas support from a product name.

The estimate interpolates the paired [response anchors](../../apps/purifier/auto-curve.md)
from index 150 through 400. Below 150 it interpolates from (0, 0) to
(150, 250). At 400 and above it saturates at 2000 ppb. These endpoints
describe a control response. The relative index depends on exposure
history and cannot determine the physical concentration uniquely.

## 4. Pairing and window timer

| SET line | Display effect |
|---|---|
| `down set_properties 91 20 "<timeout_s>,<manual>,<payload>"` | Show the pairing page with the supplied code |
| `down set_properties 91 20 "<timeout_s>"` | Show the Matter mark and time remaining on the main screen |
| `down set_properties 91 20 ""` | Hide either form |

The [parser](../../../mcu/crates/link-service/src/qr.rs) requires 1–900 s in decimal
and 11 or 21 contiguous manual-code digits for a full request. The host supplies the
Matter onboarding payload. The MCU checks length (at most 64 bytes) and
[QR capacity](../../../mcu/crates/pairing-qr/src/lib.rs). It does not verify the
payload's commissioning semantics. A code that does not fit is refused with
`-4005`. The display never truncates it.

The [QR page](../../apps/purifier/oled.md#pairing-and-identify) shows 11-digit codes next to
the QR. A 21-digit code needs the large-code page. Smartmi accepts that
request and displays the QR, but has no gesture to reveal the 21 digits.

Showing a code or timer replaces the previous one. Expiry, an empty write,
loss of the extended host or reset dismisses either. Entering a door-open or
fault state removes a displayed code. A timer can reappear when the main
screen returns. Pairing data is write-only, kept in RAM and excluded from
the request's debug output.

## 4a. Identify

`down set_properties 91 21 <seconds>` takes a decimal integer 0–600.
A positive value starts or restarts the timer. Zero stops it. The OLED
blinks a Matter mark, 500 ms Bright and 500 ms Off, over the main, boot and
feedback screens, including when power or brightness is off. Update, fault, door and
pairing pages retain their own brightness. Fan demand and mode stay unchanged.

Every OLED profile requests one [key tone](../../drivers/inputs/buzzer.md) at the start
even with key sounds disabled, except during MCU update hold. The host
tracks remaining time locally. GET returns `-4004`.

The [segment renderer](../../../mcu/apps/purifier/src/segment_display.rs) alternates
three dashes with a blank frame every 500 ms, even in standby. An open contact
or latched stall takes priority over the pattern. A positive SET requests one
[key tone](../../drivers/inputs/buzzer.md#3c-and-4-lite) regardless of the buzzer setting.
After 3 s without a poll reply identify ends.

## 5. Curves and conditional settings

The [curve](../../apps/purifier/auto-curve.md) runs locally on all eight profiles once
the speed table is ready. Field 5 of `91:30` then reads 1. The controller
forgets custom parameters at restart. Check the Auto and Sleep revision
fields independently. Zero means the local default, even with field 5 set.
The [curve record](../../../mcu/crates/link-service/src/curve_state.rs) carries
nominal RPM on every profile. Fields 15 and 16 are the target after
limits and dead band and the command after ramping. Both are zero outside
curve control. Neither is tachometer feedback. The motor can still be
stopped by an interlock. `91:12` belongs to the particle sensor.
[External air](external-air.md) page 56 identifies the winning demand
before ramping in a session. It cannot supply the post-ramp command,
curve revisions or conditional-write generation. `91:30` is readable
without a binding or an external air session.

For MCU 0.9.5 read both speed fields as RPM even on 3H. The 3H MCU in
0.9.4 reports them as whole clock Hz. Check `91:5` after reconnection
and invalidate old readings before interpreting a different version.
The field count, generation checks and zero test used by the ESP32
remain unchanged. An Auto target of 851 RPM and a ramp command of
403 RPM give this exchange, with a CR after each line.

```text
down get_properties 91 30
result 91 30 0 "1,0,0,0,1,0,100,0,5,0,100,0,0,150,851,403"
```

All four records use quoted comma-separated decimal fields. `-` denotes an
absent optional field. Booleans are 0 or 1. Mode codes are 0 Auto, 1 Sleep,
2 Favorite and 3 Manual. The two stored curves are Auto (0) and Sleep (1).
Selector 2 on `91:31` replaces the Auto curve with Custom.

| Property | Fields in wire order |
|---|---|
| `91:30` | `power,mode,mode_gen,last_mode_cause,curve_active,auto_rev,auto_gamma_x100,auto_offset,auto_cap,sleep_rev,sleep_gamma_x100,sleep_offset,sleep_cap,pm25_avg_x10,curve_target,ramp_cmd` |
| `91:31` | `set,rev,gamma_x100,offset,cap` |
| `91:32` | `mode,expect_gen,require_set,require_rev,start` |
| `91:33` | `expect_gen,power,mode` |

- `91:30` reports changes to the first 13 fields and every accepted `91:31`.
  Changes to the last three fields alone do not trigger a report. A GET
  returns the current values. The one-minute PM2.5 mean may be absent.
- `91:31` selects an anchored Auto preset (0), Sleep (1) or Custom Auto (2).
  Auto selectors share one revision. On reconnect, a companion restoring
  Custom writes a distinct revision and waits for both acceptance and the
  matching `91:30` record. A matching parameter tuple alone cannot identify
  the shape. `91:32` always uses set 0 for Auto and 1 for Sleep.
  Revision must be 1–65535, gamma × 100 must be
  60–200, offset −20 to 40 and cap 0–5 (5 means uncapped). The cap also limits what
  coarse particles ask for. A large negative offset is limited in use, and
  `91:30` returns it as written.
- `91:32` requires matching Auto/Auto or Sleep/Sleep and a nonzero revision. Generation and set revision must match. A switch
  (`start=0`) requires power on in Auto or Sleep and preserves the generation.
  A start (`start=1`) requires power off and increments the generation.
- `91:33` applies power and/or mode when the generation matches. At least
  one of those fields must be present. This handler is independent of the
  curve capability. Smartmi, 3C and 4 Lite reject Manual with `-4003`. On all profiles, `91:32` and `91:33` reject a start with `-4006` while a contact
  is open or the motor is latched. Refusal leaves the generation unchanged.

The [controller](../../../mcu/crates/purifier-core/src/controller.rs) increments its
16-bit wrapping generation on every accepted ordinary power or mode request,
including an unchanged value. A successful `91:33` increments it once.
`last_mode_cause` records the last effective mode change, 0 for an operator
request and 1 for a context switch.

## 6. Panel requests

On OLED boards, [local gestures](../../apps/purifier/controls.md) can issue `event_occured 91 1` to an extended host.
One request can be pending. The MCU sends it up to three times, at least
1 s apart, until `ok` (accepted) or `error` (refused). Refusal shows the
controller-slot notice. The protocol does not distinguish reasons. On
Smartmi, releasing both keys after the [short hold](../../apps/purifier/controls.md#two-keys)
requests commissioning. A 21-digit code still has no local page-switch gesture.
The 3H factory-reset gesture uses the ordinary `restore` line.

## 7. Host update progress

`down MIIO_net_change updating <percent>` adds an optional 0–100 value to
the existing network notification. The [display](../../apps/purifier/oled.md#update-progress)
shows the highest step in the session. Zero starts a new session and 100
finishes it. A regression after a step in 51–99 requests the
[air lamp warning](../../apps/purifier/oled.md#update-progress) on every OLED profile.
This reports a host update. The separate
`down update_fw` command requests an MCU update hold.

## Tests

The [wire tests](../../../mcu/crates/miio-device/tests/service91.rs) and
[application-facing tests](../../../mcu/crates/link-service/tests/service91.rs) cover
the probe, reports, replies, controls and reconnect behavior. Packed
segment scenarios check [reset cause](../../../sim/cortexsim/tests/segmented/protection.rs),
[identify](../../../sim/cortexsim/tests/segmented/panel.rs), [curves](../../../sim/cortexsim/tests/segmented/curve.rs)
and [external sources](../../../sim/cortexsim/tests/segmented/air.rs) against a synthetic host.
