# MIIO extensions

The MCU and a compatible host use ordinary MIIO lines for pairing, identify,
diagnostics, additional sensor readings and conditional controls. **Service 91**
is available on [all eight profiles](PURIFIER_PROFILES.md). The five OLED
profiles use the table below. The three segment panel profiles offer a
[smaller set of properties](#segment-panel-profiles).
Which values are available depends on the application, the installed
sensor and the current readings. Read the capabilities after [probing](#2-probe-and-reconnect).

See [the UART session](LINK_SERVICE.md) for line framing and timing,
[standard properties](MIIO_PARITY.md) for each product's normal controls and
[the OLED gallery](UI_GALLERY.md) for the corresponding screens.

## Applicability

The table lists the [application](../mcu/apps/purifier/) features by OLED board. **R** means GET, **W** means SET and **N** means change notification
to an extended host. A dash means the application supplies no value or action.
Properties and events have separate namespaces.

| Extension | Access | 3H (mb3) | Elite (meb1) | 4 (mb5) | 4 Pro (vb4) | Smartmi (za1) | Effect or condition |
|---|---|---|---|---|---|---|---|
| `91:1` version | R | 1 | 1 | 1 | 1 | 1 | Arms unsolicited service 91 traffic |
| `91:2` capabilities | R | Dynamic | Dynamic | Dynamic | Dynamic | Dynamic | [Bit mask](#capability-bits) at the current snapshot |
| `91:3` faults | R N | Bits 0–3, 5 | Bits 0–3, 5 | Bits 0–3, 5 | Bits 0–3, 5 | Bits 0–3, 5 | [Motor, sensors and storage](#faults-and-identity) |
| `91:4` running image | R | Plausible slot header | Yes | Yes | Yes | Yes | Running length and CRC-32 |
| `91:5` firmware | R | Image or package | Package | Package | Package | Package | Full MCU version and build |
| `91:6` MCU ID | R | Yes | Yes | Yes | Yes | Yes | Hardware identifier, separate from the sensor serial |
| `91:7` last stop | R | Yes | Yes | Yes | Yes | Yes | [How the previous run ended](#last-stop) |
| `91:10` PM1.0 | R N | H42, H44 | H42, H44 | H42, H44 | H42, H44 | H42, H44 | [Word 0](#particle-readings), legacy interpretation on H44 |
| `91:11` PM10 | R N | H42, H44 | H42, H44 | H42, H44 | H42, H44 | H42, H44 | [Word 2](#particle-readings), legacy interpretation on H44 |
| `91:12` sensor fan | R | H42 | H42 | H42 | H42 | H42 | Raw speed word of the particle sensor's internal fan |
| `91:13` sensor serial | R | H43 | H43 | H43 | H43 | H43 | Requires a successful sensor identity reply |
| `91:14` sensor kind | R | Yes | Yes | Yes | Yes | Yes | `"H42"`, `"H43"` or `"H44"` |
| `91:15` coarse index | R | H44 | H44 | H44 | H44 | H44 | Unitless, 1…100, fresh frames only |
| `91:16` native TVOC | R | — | Optional | — | — | If supported | Local sensor output in ppb |
| `91:17` estimated TVOC | R | — | Optional | — | — | Index fallback | [Local response equivalent](#local-gas-readings) in ppb |
| `91:20` pairing code | W | Both pages | Both pages | Both pages | Both pages | QR page only | [QR and manual digits](#4-pairing-and-window-timer) on the OLED |
| `91:20` window only | W | Yes | Yes | Yes | Yes | Yes | Main-screen countdown without disclosing a code |
| `91:21` identify | W | Blink and chirp | Blink and tone | Blink and tone | Blink and tone | Blink and tone | [Visual identification](#4a-identify) for up to 600 s |
| `91:30` curve state | R N | Yes | Yes | Yes | Yes | Yes | Includes the generation, also before the curve is in use |
| `91:31` set curve | W | Yes | Yes | Yes | Yes | Yes | Replace one Auto or Sleep curve in RAM |
| `91:32` conditional mode | W | Yes | Yes | Yes | Yes | Yes | Match generation, curve revision and starting state |
| `91:33` conditional settings | W | Yes | Yes | Yes | Yes | No Manual | [Generation required](#5-curves-and-conditional-settings) |
| `91:40–46` particle diagnostics | R or W | Yes | Yes | Yes | Yes | Yes | [Capture and status](PARTICLE_DIAGNOSTICS.md), active operations require a separate local grant |
| `91:50–59` cooperative Auto | R or W | Yes | Yes | Yes | Yes | Yes | [Private companion queue](EXTERNAL_AIR.md), explicit session and opt-in |
| `91:60` Auto policy revision | R | Yes | Yes | Yes | Yes | Yes | [Revision 2](EXTERNAL_AIR.md#ownership-and-negotiation), independent of the wire version |
| `event_occured 91 1` | Event | Both keys or back | Two keys or rear | Two keys or rear | Two keys or rear | Two keys | Ask the extended host to open commissioning |
| `91:62` via `range_get` | R | Yes | Yes | Yes | Yes | Yes | [Numeric domains](#numeric-domains) |
| Wider PM2.5 after probe | R N | `3:6` to 1000 | — | — | — | — | Only 3H changes its existing wire limit |
| `MIIO_net_change updating <percent>` | Host message | OLED and LED | OLED | OLED | OLED | OLED | Host update progress, independent of service 91 |

A missing readable value returns `-4004`. The wire parser can recognize an
extension even when the application supplies no matching data.

### Segment panel profiles

The 3C mb4, 3C mb4a and 4 Lite rmb1 applications implement this subset.
They use the [numeric link](../mcu/apps/purifier/src/miio/numeric/mod.rs). A probe
enables change reports even when the 4 Lite suppresses factory traffic
offline. The [report plan](../mcu/apps/purifier/src/miio/numeric/telemetry.rs)
reannounces available PM1.0 and PM10 on a new session or after a measurement
gap, even for equal values. Poll the mask and individual fields to detect loss.

| Property | Access | Value or effect |
|---|---|---|
| `91:1` | R | Version 1. GET enables extension reports |
| `91:2` | R | Base mask 834 (2 + 64 + 256 + 512). [Sensor flags](#capability-bits) add 4, 8 or 16 |
| `91:3` | R N | [Fault mask](#faults-and-identity). Only 4 Lite has a climate sensor |
| `91:4` | R | Length and CRC-32 of the padded application after the background scan |
| `91:5` | R | Firmware version and build identifier |
| `91:7` | R | Reset cause only, e.g. `"3,-,-"` for watchdog |
| `91:10`, `91:11` | R N | Local PM1.0 and PM10 compatibility fields |
| `91:12` | R | Particle sensor fan word when available |
| `91:13` | R | Cubic serial when identification succeeds |
| `91:14` | R | Detected frame kind, `"H42"`, `"H43"` or `"H44"` |
| `91:15` | R | H44 coarse index when available, unitless |
| `91:21` | W | [Identify](#4a-identify) with three blinking dashes and one key tone |
| `91:30` | R N | Auto and Sleep curves, generation and current demand |
| `91:31–33` | W | [Curve and conditional writes](#5-curves-and-conditional-settings) without Manual mode |
| `91:50` | R | Three external slots, `"010318303c3f01"` after probing. Request this field alone |
| `91:51–58` | R or W | [Private air verbs](EXTERNAL_AIR.md) |
| `91:60` | R | Auto policy revision 2 |
| `91:62` via `range_get` | R | [Numeric domains](#numeric-domains) |

The MCU ID (`91:6`) is unavailable. The pinned STM32F0 simulation models
flash size without a validated unique ID. These boards have no local gas fields
(`91:16–17`), pairing page or window (`91:20`), particle diagnostic buffer
(`91:40–46`) or source pages (`91:59`). The panel shows local readings.

Each timely `down` reply renews the probe for 3 s. Expiry closes the air
session. Read `91:1` again to resume reports and open a fresh session before
registering sources. See the [segment exchange](LINK_SERVICE.md#segment-panel-exchange).

## 1. Wire format

Use the usual CR-terminated MIIO lines. On the wire, `91:2` becomes
`91 2`. A GET result contains service, property, status and a value on
success. A SET result omits the value. The following two independent
exchanges read the base capability mask and a clear fault mask, then
request three seconds of identify feedback on an OLED profile.

```text
get_down
down get_properties 91 2 91 3
result 91 2 0 995 91 3 0 0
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
| -4001 | Unknown GET on OLED. [Segment profiles](MIIO_PARITY.md#3c-and-4-lite) use different unknown-property codes |
| -4002 | Read-only property on SET |
| -4003 | Unknown SET or unsupported operation |
| -4004 | Missing reading, unavailable state or GET of a write-only property |
| -4005 | Invalid type, format, range or QR capacity |
| -4006 | Stale generation, revision or starting state. On segment boards this includes a conditional start during a contact or motor inhibit |

The [line parser](../mcu/crates/miio-device/src/line.rs) retains only the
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

An accepted GET containing `91:1` arms the MCU. A host receiving an unsupported
version, a negative result, `error` or no reply should continue with the
[ordinary MIIO profile](MIIO_PARITY.md). The stock 3H v17 MCU returns
`result 91 1 -4001`. Direct GET and SET requests are parsed even before the
probe. The [private air session](EXTERNAL_AIR.md) requires a successful probe.
Unsolicited extension reports and commissioning requests go only to an
extended host.

On OLED profiles, after 3 s without a reply to `get_down`, the MCU no longer counts the host as extended, restarts the
profile's identity sequence and cancels pending pairing display and identify
state. After an MCU reset no host counts as extended. A host can resend the remaining duration
of an open window, network state and progress after reconnect.

OLED notifications use separate `properties_changed` lines at least 200 ms apart.
Only available values are included. An acknowledged value normally stays quiet
until it changes. PM1.0 and PM10 are announced again after reconnection, a
sensor change or a gap in availability. Every accepted `91:31` write also
requests a curve report. Loss of a reading never sends a fabricated zero.
Check `91:3` and refresh `91:2` if a sensor becomes stale.

## 3. Service 91 properties

### Capability bits

The [OLED link](../mcu/crates/link-service/src/host_link/property_state.rs)
and [segment link](../mcu/apps/purifier/src/miio/numeric/mod.rs) build the mask from
the current snapshot. With a ready curve and no sensor fields the OLED
value is **995** (1 + 2 + 32 + 64 + 128 + 256 + 512) and the segment value is **834**.

| Mask value | Meaning | Availability |
|---:|---|---|
| 1 | Pairing display | OLED only, subject to the available pages |
| 2 | Curve commands `91:31` and `91:32` supported | All eight profiles once the speed table is ready. Earlier writes return `-4003`. |
| 4 | PM1.0 or PM10 available | Fresh H42 or H44 frame |
| 8 | Particle sensor fan reading | Fresh H42 frame |
| 16 | Particle sensor serial | Identified H43 sensor |
| 32 | Timer-only pairing window | OLED only |
| 64 | Identify | All eight profiles |
| 128 | [Particle diagnostics](PARTICLE_DIAGNOSTICS.md) | All five OLED profiles, independent of sensor presence and TX permission |
| 256 | [External measurements](EXTERNAL_AIR.md) | All eight profiles. Read `91:50` for capacity. The bit alone never enables participation. |
| 512 | [Numeric domains](#numeric-domains) | One GET or SET domain per negotiated request. All eight profiles. |

Typical masks on OLED and segment panels respectively are 1007 and 846 for
H42, 1011 and 850 for an identified H43, and 999 and 838 for H44. A stale sample removes the reading-dependent
flags. A cached serial is hidden as soon as the frame header or version byte differs from the
identified sensor. A confirmed replacement or MCU restart clears the old identity.

### Particle readings

H42, H43 and H44 refer to the first UART header byte (`42`, `43` or `44` hex).
All eight profiles export [sensor words 0 and 2](../mcu/crates/drivers/pms/src/lib.rs)
as `91:10` and `91:11`. H42 supplies CF=1 PM1.0 and PM10 in µg/m³. H44
retains the mapping for compatibility, with a provisional mass interpretation.
H42 also supplies word 3 as the sensor fan
reading in the sensor's own units. The purifier's main motor has a separate [RPM property](MIIO_PARITY.md).
On H43 the [identity exchange](PM2008M_UART.md) supplies five 16-bit words,
encoded for `91:13` as 20 quoted lower-case hex digits in big-endian word order.

`91:14` names the header byte. It has no value before the first valid frame,
then survives silence and changes on the first valid frame of another kind.
Three consecutive frames with a new header or version confirm a replacement for H43 identification.
A different header immediately hides the H43 serial. The measurement
fields `91:10`, `91:11`, `91:12` and `91:15` expire five seconds after
the last valid frame, including during scheduled sleep and warm-up. A valid
frame without a measurement also makes that field unavailable. Some factory
PM2.5 properties keep their last reading through the
[scheduled hold](DRIVER_PMS.md#frame-and-freshness).

All eight profiles return the [H44 index](DRIVER_PMS.md#h44-secondary-channel) on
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
`3:6` at 600. The [MIIO adapter](../mcu/crates/link-service/src/host_link/property_state.rs)
also preserves the factory H42 encoding outside 3H, the H44 range of 1–600
on Elite and the H44 minimum of 1 on Smartmi. These encodings affect only
radio values. Local PM2.5 comes from the same
[decoder and calibration](DRIVER_PMS.md) on every board.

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
when they have the same limits. The [OLED resolver](../mcu/crates/miio-device/src/profile/ranges.rs)
and [segment resolver](../mcu/apps/purifier/src/miio/numeric/range.rs) list the
supported fields. PM2.5 is read-only on every profile.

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

[The fault mask](../mcu/crates/link-service/src/modes_and_faults.rs) combines independent
conditions. Bit 0 indicates stall backoff, bit 1 a latched motor stop, bit 2
stale PM data and bit 3 stale [temperature or humidity](DRIVER_TH.md).
Climate and particle samples have a 5 s freshness limit. Some OLED profiles
[retain radio readings](DRIVER_PMS.md#frame-and-freshness) during scheduled
sleep and warm-up. Bit 5 indicates a settings EEPROM fault. Door and grille
states are separate. On segment boards the supervisor uses zero retries,
so a stall latches directly without backoff. Both 3C profiles omit bit 3.
Invalid preferences or failed EEPROM transfers can set bit 5 independently
of the [filter record](DRIVER_EEPROM.md#3c-and-4-lite).

| Property | Quoted result | Source |
|---|---|---|
| `91:4` | `"<decimal length>,<8 hex digits>"` | 3H: from the running [slot](IMAGE_FORMAT.md). Others: the program in the [transfer file](IMAGE_FORMAT.md) with its padding, without the checksums of the file |
| `91:5` | `"<major>.<minor>.<patch>+<8 hex digits>"` | Version of the running image on 3H if it is signed, otherwise the package version with the first eight digits of the commit. Zero when tracked files have changed or Git cannot supply the commit |
| `91:6` | 24 lower-case hex digits | 96-bit MCU ID on OLED profiles only |

The [board identity adapter](../mcu/boards/purifier-boards/src/boot/identity.rs)
supplies the running image identity according to the loader contract.
The [3H slot reader](../mcu/boards/purifier-boards/src/boot/slot_identity.rs) checks that
the stored length fits the slot and the CRC is nonzero. It returns these
header fields without recalculating the CRC. The [version decoder](../mcu/crates/slot-image/src/lib.rs)
uses a recognized `MSIG` block with a matching length. A host can compare
`91:4` and `91:5` after an [update](UPDATE_ENTRY.md) of the controller.

Both [UART input paths](../mcu/apps/purifier/src/miio/mod.rs) answer
`down get_properties 91 5` before and after the service probe. The
[version selector](../mcu/crates/link-service/src/firmware_version.rs)
supplies the four fields to the [wire encoder](../mcu/crates/miio-device/src/wire_value.rs).
The [exchange test](../mcu/apps/purifier/tests/miio.rs) checks the exact
reply on each profile. The factory `mcu_version` handshake remains separate.

### Last stop

`91:7` is read-only. OLED profiles return `"<cause>,<step>,<stop>"`.
The cause describes the current start. Step and stop describe the previous run.
3C and 4 Lite report `"<cause>,-,-"` from [reset flags](../mcu/apps/purifier/src/runtime/segments/boot.rs).
They retain a motor latch separately.

| Field | Values |
|---|---|
| Cause | 0 power or reset pin, 1 software, 3 watchdog |
| Step | What began last: 0 the start, 1 input, 2 keys, 3 control, 4 host line, 5 storage and tag, 6 climate sensor, 7 display, 8 idle |
| Stop | 0 none noted, 1 panic, 2 fault, 3 motor deadline, 4 no answer from the host (older firmware), 5 ended for an update of the controller |

Stop 5 says that the run ended for an update, not whether the update succeeded.
Step and stop are [kept over a reset](FAULT_STOP.md#after-a-stop-on-the-five-oled-profiles) and not
over a loss of power. A controller that stays stopped does not answer, so after
unplugging it nothing is left to read. On all five boards the motor supervisor runs independently of these steps.

### Local gas readings

Poll `down get_properties 91 16 91 17` after negotiation. Both fields are
read-only and never generate spontaneous traffic. No new capability bit
is required. Each is unavailable (`-4004`) on a missing or expired sample.
A zero native reading is valid. Only the local [gas driver](DRIVER_TH.md#optional-gas-measurements)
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

The estimate interpolates the paired [response anchors](AUTO_CURVE.md)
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

The [parser](../mcu/crates/link-service/src/qr.rs) requires 1–900 s in decimal
and 11 or 21 contiguous manual-code digits for a full request. The host supplies the
Matter onboarding payload. The MCU checks length (at most 64 bytes) and
[QR capacity](../mcu/crates/pairing-qr/src/lib.rs). It does not verify the
payload's commissioning semantics. A code that does not fit is refused with
`-4005`. The display never truncates it.

The [QR page](UI_OLED.md#pairing-and-identify) shows 11-digit codes next to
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

3H requests one [chirp](DRIVER_BUZZER.md) at the start even with key sounds
disabled, except during MCU update hold. The other OLED models play their key
[tone](DRIVER_BUZZER.md#elite-4-4-pro-and-smartmi) in the same way. The host
tracks remaining time locally. GET returns `-4004`.

The [segment renderer](../mcu/apps/purifier/src/segment_display.rs) alternates
three dashes with a blank frame every 500 ms, even in standby. An open contact
or latched stall takes priority over the pattern. A positive SET requests one
[key tone](DRIVER_BUZZER.md#3c-and-4-lite) regardless of the buzzer setting.
After 3 s without a poll reply identify ends.

## 5. Curves and conditional settings

The [curve](AUTO_CURVE.md) runs locally on all eight profiles once
the speed table is ready. Field 5 of `91:30` then reads 1. The controller
forgets custom parameters at restart. Check the Auto and Sleep revision
fields independently. Zero means the local default, even with field 5 set.
The controller calculates `curve_target` and `ramp_cmd` in nominal RPM.
The [v17 encoder](../mcu/crates/link-service/src/curve_state.rs) reports
`floor(RPM / 4)` in whole fan-clock Hz on 3H. Other profiles report RPM.

All four records use quoted comma-separated decimal fields. `-` denotes an
absent optional field. Booleans are 0 or 1. Mode codes are 0 Auto, 1 Sleep,
2 Favorite and 3 Manual. Curve sets are 0 Auto and 1 Sleep.

| Property | Fields in wire order |
|---|---|
| `91:30` | `power,mode,mode_gen,last_mode_cause,curve_active,auto_rev,auto_gamma_x100,auto_offset,auto_cap,sleep_rev,sleep_gamma_x100,sleep_offset,sleep_cap,pm25_avg_x10,curve_target,ramp_cmd` |
| `91:31` | `set,rev,gamma_x100,offset,cap` |
| `91:32` | `mode,expect_gen,require_set,require_rev,start` |
| `91:33` | `expect_gen,power,mode` |

- `91:30` reports changes to the first 13 fields and every accepted `91:31`.
  Changes to the last three fields alone do not trigger a report. A GET
  returns the current values. The one-minute PM2.5 mean may be absent.
- `91:31` replaces a set. Revision must be 1–65535, gamma × 100 must be
  60–200, offset −20 to 40 and cap 0–5 (5 means uncapped). The cap also limits what
  coarse particles ask for. A large negative offset is limited in use, and
  `91:30` returns it as written.
- `91:32` requires matching Auto/Auto or Sleep/Sleep and a nonzero revision. Generation and set revision must match. A switch
  (`start=0`) requires power on in Auto or Sleep and preserves the generation.
  A start (`start=1`) requires power off and increments the generation.
- `91:33` applies power and/or mode when the generation matches. At least
  one of those fields must be present. This handler is independent of the
  curve capability. Smartmi, 3C and 4 Lite reject Manual with `-4003`. On the segment
  profiles, `91:32` and `91:33` reject a start with `-4006` while a contact
  is open or the motor is latched.

The [controller](../mcu/crates/purifier-core/src/controller.rs) increments its
16-bit wrapping generation on every accepted ordinary power or mode request,
including an unchanged value. A successful `91:33` increments it once.
`last_mode_cause` records the last effective mode change, 0 for an operator
request and 1 for a context switch.

## 6. Panel requests

On OLED boards, [local gestures](PANEL_INPUT.md) can issue `event_occured 91 1` to an extended host.
One request can be pending. The MCU sends it up to three times, at least
1 s apart, until `ok` (accepted) or `error` (refused). Refusal shows the
controller-slot notice. The protocol does not distinguish reasons. On
Smartmi, releasing both keys after the [short hold](PANEL_INPUT.md#two-keys)
requests commissioning. A 21-digit code still has no local page-switch gesture.
The 3H factory-reset gesture uses the ordinary `restore` line.

## 7. Host update progress

`down MIIO_net_change updating <percent>` adds an optional 0–100 value to
the existing network notification. The [display](UI_OLED.md#update-progress)
shows the highest step in the session. Zero starts a new session and 100
finishes it. On 3H a regression after a step in 51–99 lights the red AQI
LED until the session ends or restarts. This reports a host update. The separate
`down update_fw` command requests an MCU update hold.

## Tests

The [wire tests](../mcu/crates/miio-device/tests/service91.rs) and
[application-facing tests](../mcu/crates/link-service/tests/service91.rs) cover
the probe, reports, replies, controls and reconnect behavior. Packed
segment scenarios check [reset cause](../sim/cortexsim/tests/segmented/protection.rs),
[identify](../sim/cortexsim/tests/segmented/panel.rs), [curves](../sim/cortexsim/tests/segmented/curve.rs)
and [external sources](../sim/cortexsim/tests/segmented/air.rs) against a synthetic host.
