# MIIO properties, actions and events

Start with the model in the [startup announcement](README.md#startup).
An address such as `2:1` can mean fault on one purifier and power on another.
Properties, actions and events also use independent namespaces. The [3H v17
cache](../../../mcu/crates/miio-device/src/properties_v17.rs) and [other four profiles](../../products/purifier/README.md)
share a line parser and [service 91](../service-91/README.md). The tables say what the
firmware of each model answers. [Where the original does otherwise](#differences-from-the-original-firmware)
is a table of its own.

See [3C and 4 Lite](#3c-and-4-lite) for their numeric property map and
[segment subset of service 91](../service-91/README.md#segment-panel-profiles).

Power writes change the requested state. A latched motor fault survives power writes
and a processor reset. See [local restart](../../apps/purifier/controls.md) for panel controls.
A 3H with a [confirmed open door](../../drivers/motors/contacts-and-feedback.md#3h) answers
`down set_properties 2 2 true` with `result 2 2 1`. OFF remains writable.
Opening the door long enough to cancel a run leaves `2:2` false after closure.

## Common property lookup

The next two tables cover OLED profiles. **R** denotes GET and **W** denotes SET. A dash means the profile has no
binding. A listed value can still be unavailable.

| Field | Access | 3H (mb3) | Elite (meb1) | 4 (mb5) | 4 Pro (vb4) | Smartmi (za1) |
|---|---|---|---|---|---|---|
| Power | R W | 2:2 | 2:1 | 2:1 | 2:1 | 2:1 |
| Fault number | R | 2:1 | 2:2 | 2:2 | 2:2 | 2:2 |
| Mode | R W | 2:5 | 2:4 | 2:4 | 2:4 | 2:5 |
| Manual level | R W | 2:4 | 2:5 | 9:9 | 9:9 | — |
| Favorite index | R W | 10:10 | 14:1 | 9:5 | 9:5, 15:1 | 10:10 |
| PM2.5 | R | 3:6 | 3:4 | 3:4 | 3:4 | 3:6 |
| Relative humidity | R | 3:7 | 3:1 | 3:1 | 3:1 | 3:7 |
| Temperature | R | 3:8 | 3:7 | 3:7 | 3:7 | 3:8 |
| Display unit | R W | 15:12 | 15:1 | 14:1 | 14:1 | 16:1 |
| Filter life (%) | R | 4:3 | 4:1 | 4:1 | 4:1 | 4:3 |
| Used filter hours | R | 4:5 | 4:3 | 4:3 | 4:3 | 4:5 |
| Buzzer preference | R W | 5:1 | 6:1 | 6:1 | 6:1 | 5:1 |
| Brightness | R W | 6:1 | 13:2 | 13:2 | 13:2 | 6:1 |
| Child lock | R W | 7:1 | 8:1 | 8:1 | 8:1 | 7:1 |
| Measured RPM | R | 10:8 | 9:1 | 9:1 | 9:1 | 10:11 |
| Target RPM | R | 10:9 | — | 9:4 | 9:4 | — |
| Filter door open | R | 15:5 | — | 9:6 | 9:6 | — |

The 3H also accepts a direct speed request on `10:8`. Its `15:10` is a
read-only alias of `2:4`. The two favorite addresses of 4 Pro share one
setting. Smartmi `10:10` is readable, writable and included in notifications. Measured speed above 3000 RPM is
unavailable on 3H and Smartmi. The 4 and 4 Pro target reading is limited to
2000 RPM.

- Power, lock and buzzer use `true` or `false`. Mode codes are 0 Auto,
  1 Sleep, 2 Favorite and 3 Manual. Smartmi rejects Manual. Manual levels
  run from 1 to 3. Favorite indices are 0–11 on 4 and 4 Pro, 0–14 elsewhere.
  4 and 4 Pro read 12 when the favorite speed is not in the list.
- Brightness codes 0, 1, 2 mean Bright, Dim, Off on 3H and Smartmi.
  Elite, 4 and 4 Pro use Off, Dim, Bright. The [display unit](../../apps/purifier/oled.md)
  uses 0/1 for Celsius/Fahrenheit on 3H and 1/2 on all other boards.
- Humidity is a whole percent. Temperature stays in Celsius with one decimal
  place on the wire, regardless of display preference. The accepted readout
  range is −40 to 125 °C on 3H and −30 to 100 °C elsewhere. See the
  [climate sensors](../../drivers/sensors/climate.md) and [PM2.5 limits](../service-91/README.md#particle-readings).
- 3H and Smartmi report one fault in priority order, 2 for a latched stop,
  1 for stall backoff, 3 for the particle sensor or 4 for climate. Elite,
  4 and 4 Pro report 1 for the particle sensor or 2 for climate, with a
  separate stalled-motor event. 4 and 4 Pro add 4 for a missing filter tag. Zero means no listed condition. [Service 91](../service-91/README.md#faults-and-identity)
  can report several conditions together.
- The [3H filter account](../../apps/purifier/filter-life.md#3h-tag-reconciliation) starts from
  recognised EEPROM and reconciles a readable tag. An interrupted UID
  update requires a complete tag read. Elite, 4, 4 Pro and Smartmi take
  filter life from the [tag](../../drivers/storage/rfid.md#elite-4-4-pro-and-smartmi).
  Until the first readable tag in a closed-door interval, those four
  omit the values from reports and return `-4004`. This also prevents a
  spent-filter transition. If a later scan loses the reader, the last
  account remains readable. Writes and resets require a fresh selection.

## Additional product properties

| Product | Property | Access | Meaning |
|---|---|---|---|
| Elite, 4 Pro | 3:8 | R | Coarse particle index, 1–100, unitless |
| Elite, 4 Pro | 3:9 | R | Air-quality band, 0–5 |
| 4, 4 Pro | 4:4 | R | Days until the [filter](../../apps/purifier/filter-life.md#elite-4-4-pro-and-smartmi) is worn |
| 4, 4 Pro | 2:5 | R W | Band of the requested target before ramping, 1 up to that of manual level 1, 2 up to level 2, 3 above. It stays when the unit goes off. A write selects Manual at that level, as on 9:9 |
| 4, 4 Pro | 9:2 | R W | Favorite speed, 200–2300 RPM. It need not be in the list. The motor keeps to its own range |
| 4, 4 Pro | 12:1 | R | [Filter tag](../../drivers/storage/rfid.md#elite-4-4-pro-and-smartmi) UID, last byte first |
| 4, 4 Pro | 12:2, 12:4, 12:5 | R | Tag pages 4, 6 and 7, four hex bytes each. Not in reports |
| 4 Pro | 12:3 | R | Tag page 5 as a decimal number, one digit per byte. A byte that is no ASCII digit counts as 0 |
| 4 | 12:3 | R | Tag page 5, four hex bytes. Not in reports |
| 4, 4 Pro | 9:8 | R | Why the controller started: 0 power, 1 software, 3 watchdog |
| 4, 4 Pro | 9:10 | R W | Dialling code of the country as the host wrote it, −1 before. Saved at EEPROM `0x98`. The original restarts after a write, this firmware has no setting that depends on it |
| 4 Pro | 9:12 | R | Areas in m² for the twelve favorite levels, another list for filters with product number 50 |
| 4, 4 Pro | 11:3 | R | Band of PM2.5 alone, 0–5 |
| 4, 4 Pro | 11:4 | R W | Counts down in seconds from what the host wrote |
| 4, 4 Pro | 10:1 | R W | Used filter hours, 0–10000. A write goes onto the tag |
| 4, 4 Pro | 11:1 | R | Cleaned air in m³ |
| 4, 4 Pro | 11:2 | R | Mean of fresh local PM2.5 samples taken every five minutes switched on |
| Elite | 2:6, 2:7 | R W | [Plasma stage and UV lamp](#ionizer-plasma-and-uv) may run |
| 4, 4 Pro | 2:6 | R W | [Ionizer](#ionizer-plasma-and-uv) may run |
| Elite | 9:8 | R | Reset cause as on 4 and 4 Pro |
| Elite | 11:4 | R W | Countdown as on 4 and 4 Pro |
| Elite | 9:12 | R | Areas in m² for the fifteen favorite levels |
| Elite | 10:1 | W | Used filter hours, 0–10000 |
| Elite | 12:1, 12:3 | R | Filter tag UID, first byte first, and tag page 5 as on 4 Pro |
| Smartmi | 9:1 | R | Hours a filter lasts, 3500 |
| Smartmi | 9:2 | R W | Used filter hours, 0–10000 |
| Smartmi | 12:1 | R | Seconds switched on |
| Smartmi | 13:1, 13:2 | R | Cleaned air in m³ and mean of the PM2.5 samples. The original counts 25 m³ an hour at any speed |
| Smartmi | 13:4, 13:8 | R | Band limits of PM2.5 as text, and the band, 0–5 |
| Smartmi | 14:1–14:5 | R | Tag UID, last byte first, and pages 4 to 7, last byte first |
| Smartmi | 15:6 | R | Why the controller started, as `9:8` |
| Smartmi | 3:1 | R | [Gas](../../../mcu/crates/product-inputs/src/gas.rs) reading, 0–500 |
| Smartmi | 15:13 | R W | [Serial gestures](../../apps/purifier/controls.md#smartmi) enabled |

Used hours can be set and reset only with a readable tag. Without one the write
returns `-4004`. The counters of 4, 4 Pro and Smartmi are stored every five
minutes. A new memory reads as −1 and the counters go on from there, as in the
original. Factory radios on 4 and 4 Pro receive the volume at 11:1.
4 Pro also sends the filter areas at 9:12. The factory cloud snapshot on
both includes 1:5. The candidate sends an empty string when the identifier
is unknown, keeping erased bytes off the wire. See the [packet sequences](../../../sim/comparison/README.md#report-grouping-and-cadence).

The [pinned factory runs](../../../sim/comparison/README.md) show
`set_mcu_auto_ota on` on 4, 4 Pro and 4 Lite. Elite 0057 does not emit it
in this sequence. The candidate must never issue the command. Its effect
on actual radio updates remains unqualified. The host can still describe
an ESP32 update using [progress messages](README.md#line-exchange).

On Elite, 4 and 4 Pro the service 12 tag values are quoted. Without a tag
they read as zeros and are omitted from reports. On Smartmi service 12
counts running time and service 14 identifies the tag. The original
firmware of 4 and 4 Pro takes any number on `9:2`.

The [coarse index](../../drivers/sensors/particles.md) is unitless. The shared local air-quality
bands use inclusive PM2.5 boundaries of 20, 35, 55, 100 and 150 µg/m³,
and coarse boundaries of 8, 16, 24, 32 and 41. The 3H v17 reporting
bands below belong to the OEM radio protocol.

### Factory reads before configuration

On 3H with a valid marker, erased words read as the factory speed table,
Favorite 14 (2150 RPM), a 3500 h filter limit and Celsius. These defaults
apply to the radio view only. Stored values, including a Favorite selection
of zero, take precedence. An unrecognized image cannot supply a table.

With erased settings, 4 and 4 Pro expose −1 on `9:2` and `14:1`, and 12 on
`9:5`. Elite and Smartmi expose Favorite 14. These encodings describe the
wire state and never set a motor target. A valid explicit selection replaces
the initial value even when it equals the internal default.

The pinned reads give `9:11` = 0 on 4 and −1 on 4 Pro. Elite returns 0 on
`9:10`. Its `9:11` packs two uppercase country bytes in network order.
A bare `EU` gives 17749 and a prefixed `country_code EU` gives 0.
Smartmi returns 1 on `13:5` and `13:7`, and 0 on `15:8` and `15:9` in
this fixture. The meaning of `15:10–12` remains unresolved.

## 3C and 4 Lite

The [numeric properties](../../../mcu/apps/purifier/src/miio/numeric/mod.rs) below use
the [segment radio exchange](README.md#segment-panel-exchange).
Both 3C revisions use direct Favorite RPM. 4 Lite uses a level index.

| Field | Access | 3C mb4 and mb4a | 4 Lite rmb1 |
| --- | --- | --- | --- |
| Power | R W | `2:1` boolean | `2:1` boolean |
| Motor fault | R | `2:2` text `"null"` | `2:2` 2 if latched, else 0 |
| Mode | R W | `2:4` 0 Auto, 1 Sleep, 2 Favorite | Same |
| Favorite | R W | `9:3` 300…2200 RPM | `9:11` level 0…14 |
| Measured RPM | R | `9:1` | `9:1` |
| Local PM2.5 | R | `3:4` | `3:4` |
| Humidity and temperature | R | — | `3:1` whole %RH and `3:7` whole °C |
| Temperature display unit | R W | — | `14:1` 1 Celsius, 2 Fahrenheit |
| [Filter life and use](../../apps/purifier/filter-life.md#3c-and-4-lite) | R | `4:1` %, `4:3` hours | `4:1` %, `4:3` days used, `4:4` days left |
| Buzzer and child lock | R W | `6:1` and `8:1` booleans | Same |
| Display | R W | `7:1` enable, `7:2` brightness 0…8 | `13:2` brightness 0…2 |
| Countdown in seconds | R W | `9:4` nonnegative, ticks of 2 s | `11:4` 0…65535, ticks of 10 s |
| Country | R W | — | `9:10` radio region. A valid SET leaves the radio's value in effect |

3C reports a PM2.5 placeholder of 20 for the first 22,120 ms on mb4 and
12,220 ms on mb4a. GET, display and control use real readings throughout.
A 4 Lite countdown report carries the last value set. GET returns the
remaining interval. Expiry leaves the motor request unchanged.

4 Lite actions `2:1`, `9:1` and `4:1` toggle power, cycle the mode and
reset filter use. An unknown action returns bare `result`. 3C has no
action handler and answers `result -4006`. Unknown factory GETs return `-4005`
on 3C and `-4003` on 4 Lite. Unknown service 91 GETs return `-4001` on
every board. When reports are enabled, both families
use events `9:1` for a latched stall and `9:3` for an opening during a run.
[UART tests](../../../sim/cortexsim/tests/segmented/radio.rs) check the reply
forms and sequencing. The [settings map](../../apps/purifier/eeprom-layout.md#3c-and-4-lite)
lists the persisted fields.

## Actions and events

| Operation | 3H | Elite | 4 | 4 Pro | Smartmi |
|---|---|---|---|---|---|
| Action, toggle power | 8:1 | 2:1 | 2:1 | 2:1 | — |
| Action, next mode | 8:2 | 9:1 | 9:1 | 9:1 | — |
| Action, next manual level | — | 9:2 | 9:2 | 9:2 | — |
| Action, filter use back to 0 | — | — | 4:1 | 4:1 | — |
| Event, locked input | 8:1 | 9:2 | 9:2 | 9:2 | 8:1 |
| Event, motor latch | — | 9:1 | 9:1 | 9:1 | — |
| Event, door opening | 9:2 | 9:4 | 9:3 | 9:3 | 9:2 |
| Event, grille opening | — | — | 9:4 | 9:4 | — |
| Event, filter spent | 9:1 | 9:5 | 9:5 | 9:5 | 9:1 |

On OLED boards the next-mode action follows the [local cycle](../../apps/purifier/controls.md). The level
action wraps 3 to 1. Opening events require power on and a transition while
the link is ready. A door already open at identification does not emit an
opening event. A motor event uses the rising edge of the latch. A spent-filter
event requires filter life to reach zero. The [link](README.md) queues
up to four ordinary events. Commissioning uses a separate [request](../service-91/README.md#6-panel-requests).

## Ionizer, plasma and UV

| Model | Setting | Output |
|---|---|---|
| 4, 4 Pro | 2:6 | Ionizer on PC13 |
| Elite | 2:6 | Plasma stage on PC11 |
| Elite | 2:7 | UV lamp on PB3 |

An output is high while the unit is on, the fan runs and the setting is true.
The settings are true until the host changes them, also when the settings memory
cannot be read. The Elite's plasma stays off in Sleep, where `2:6` reads false,
until it is switched on there. Switching it off in any mode ends that. Off in Sleep
does not change the other modes. The outputs are low from the first instructions
until the settings are known. They go off at once, from the interrupt that stops
the fan, at an open door or lid, on a fault and when the
[deadline](../../apps/purifier/motor-deadlines.md) is missed. They are also off during a stall
pause and the update hold. The originals keep them on during a stall pause.
Opening a contact switches the unit off, so closing it switches nothing on.

## Lights

The light beside the display uses the worse available band from fresh local
PM2.5 and coarse readings. The OEM wire properties can describe a different
band. For example, `11:3` on 4 and 4 Pro reports PM2.5 alone. The values below
are timer duties in percent.

| Model | Channels | Bands 0 to 5 at full brightness | Dimmed |
|---|---|---|---|
| 3H | Green PA6, orange PA7, red PB0 | 10 on green for 0 and 1, orange for 2 and 3, red for 4 and 5 | 3 |
| Elite | PA9, PC7, PC8 | 0/0/70, 100/50/40, 100/15/5, then 0/100/0 | A fifth |
| 4, 4 Pro | Green, red | 4/0, 6/9, 1/9, then 0/7 | 3/0, 2/3, 1/4, then 0/3 |
| Smartmi | PA6, PA7, PB0 | 30 on the first for 0 and 1, the second for 2 and 3, the third for 4 and 5 | 15 |

The air lamp normally stays dark with the display off, without a reading
or in standby. A [host update warning](../../apps/purifier/oled.md#update-progress)
requests the brightest band-5 colour even in standby. Open contacts,
a latched motor fault, an MCU update hold and pending settings suppress
the warning. Elite and Smartmi have separate key lights.

| Model | Channels | Bright | Dimmed | Display off | Unit off |
|---|---|---|---|---|---|
| Elite | PA15, PB10 | 100, 100 | 10, 10 | 10, 10 | 0, 10 |
| Smartmi | PB1 | 70 | 50 | 10 | 10 |

## Differences from the original firmware

| Model | Original | This firmware |
|---|---|---|
| 4 Pro | Direct H44 word even for selector 1 | Uses the shared [H44 selector](../../drivers/sensors/particles.md#h44-secondary-channel) from the first valid frame, so the index, band and Auto target can differ |
| 3H, 4, 4 Pro | PM2.5 of an [H43 sensor](../../drivers/sensors/particles.md#h43-identity-and-calibration) as sent | On all seven purifiers, a validated coefficient of 115 changes a raw 60 to 52. With no valid coefficient the reading stays raw. |
| 3H, 4, 4 Pro | After a power cut the controller alone comes back switched off, with the child lock off. What the original ESP32 then does has not been seen | Comes back in its mode, with the lock as it was |
| 4 Lite | Stores child lock but starts unlocked in simulation | Restores lock with a valid [preference group](../../apps/purifier/eeprom-layout.md#3c-and-4-lite) |
| 3C and 4 Lite | Original application and transfer observed without a qualified loader | Rejects `update_fw` with `-5001` and never issues `set_mcu_auto_ota on` |
| 3H | `3:6` ends at 600 | Wire limit 1000 for an [extended host](../service-91/README.md), otherwise 600 |
| Elite, 4, 4 Pro, Smartmi | An action it does not know gets an empty `result` | `-4003` |
| Elite | Additional tag reads on `12:2`, `12:4` and `12:5` | Unmapped |
| Smartmi | Additional reads on `15:10`–`15:12` | Unmapped |
| Smartmi | A property it does not know gets no answer | `-4001` |
| 4 Pro | Some 4 s intervals between fan speed changes at four particle frames per second in simulation | [500 ms minimum between running speed changes, 2 s stall window](../../apps/purifier/motor-supervision.md) |
| 4 Pro, Smartmi | The line of the fan's clock rests high with the fan stopped | Low |
| 4, 4 Pro | A device that holds the sensor bus blocks it, and settings are not stored | [The bus is freed](../../drivers/buses/i2c.md#a-blocked-bus) |
| Elite, 4, 4 Pro | Reset state between scans remains unconfirmed | [CLRC663](../../drivers/storage/rfid.md#start-of-the-reader) out of reset with RF field off |
| Elite | The timer of the buzzer keeps its last pitch between tones, without a sound | Off |
| 4 | The air-quality light at 985 Hz | 1000 Hz |
| Smartmi | All lights on for two seconds after power is applied. The light fades in and stays on during an update | No lamp test or fade. The air lamp stays dark during MCU handoff. A host update can trigger the [progress warning](#lights) |

## 3H v17 compatibility

The 3H profile keeps the v17 property and action IDs. The Rust parser
accepts 32 entries per batch with a 511-byte line limit. The v17 result
buffer held 300 bytes. A factory host receives individual notifications
including a preset after ON and a mode after OFF. After a 91:1 probe the
candidate sends up to 20 available properties, followed by changed values.
The extended snapshot uses this order

```text
2:2   2:5   2:4   10:10  3:6   3:7   3:8   2:1   4:3   4:5
7:1   6:1   5:1   12:1   13:1  13:6  14:1  15:9  15:10 15:12
```

The following table supplements the common properties with the 3H's
[EEPROM slots](../../apps/purifier/eeprom-layout.md) and v17-specific controls. Stored settings
are read from a recognized image. [Persistence](../../../mcu/apps/purifier/src/storage/settings.rs)
validates them before application and schedules writes on change.
The [display capability](../../../mcu/crates/miio-device/src/profile.rs)
controls the availability of brightness, display enable and the unit at
`15:12`. The stored application value at `15:1` is independent of the display.

| ID | Access | Meaning and storage |
|---|---|---|
| 2:2 | R W | Power, slot `0x3F` |
| 2:4, 2:5 | R W | Combined mode word `0x00`. Auto 0, Sleep 1, levels 1/2/3 encoded as 5/4/2, Favorite 6 |
| 5:1, 6:1, 7:1 | R W | Buzzer, brightness and lock in `0x1D`, `0x1C` and `0x43` |
| 6:6 | R W | Display enable. Off saves the preceding nonzero level in RAM. On restores it or defaults to Bright |
| 9:1 | R W | Filter lifetime, 2000–6000 h, `0x69`. An erased or invalid value reads as 3500 h without rewriting the cell |
| 9:2 | R W | Used hours. SET and its `91:62` domain span 0 to the effective lifetime from `9:1`. Both require recognized EEPROM, a closed door and a readable current tag. Zero clears [use](../../apps/purifier/filter-life.md#persistence-and-reset) without restarting the save interval |
| 10:1–10:7 | R | Historical Auto slots `10:1` and `10:4` (see [endpoint scaling](../../apps/purifier/auto-curve.md)), manual levels 3/2/1 at `10:2`, `10:3`, `10:5`, Sleep `10:6`, Favorite `10:7`. Slots `0x4A` down to `0x45`, then `0x4B` |
| 10:2, 10:3, 10:5–10:7 | W | Speed, 300–2200 RPM. Updates the speed table |
| 10:8 | R W | Measured RPM on GET. SET requests 300–2200 RPM until the mode generation changes, subject to supervision |
| 10:9 | R | Applied clock converted to target RPM |
| 10:10 | R W | Favorite index stored as speed in `0x4B`. For an unlisted speed the controller reports the last valid preset, or the default at boot, in place of the internal sentinel 15 |
| 12:1 | R | Running seconds, `0x0C` |
| 13:1 | R | Purified volume from running time and the speed's CADR, `0x5A` |
| 13:2, 13:3 | R | Mean PM2.5 and sample count from `0x5B` and `0x5C` |
| 13:4 | R | Quoted band limits. Defaults to `"35,75,115,150,250"` |
| 13:5 | R | `"ready"` with a reading, `"waiting"` otherwise |
| 13:6 | R W | Second threshold for the OEM wire band only, 36–114, stored at `0x71`. An erased or invalid word reads as 75 in 13:4 and 13:6. The same limit determines 13:8. Only an accepted write changes the stored threshold |
| 13:7, 13:8 | R | Waiting flag and band 0–5 |
| 13:9 | R W | Legacy AQI heartbeat value, 0–65534, retained in RAM. Local operation and boot qualification are independent of this value. |
| 14:1 | R | Filter tag UID, colon-separated hex, last byte first |
| 14:2–14:5 | R | Tag pages 4–7, four colon-separated hex bytes each. Defaults to `"0:0:0:0"` |
| 15:1 | R W | Application value, `0x0D` |
| 15:2 | R | Country, `0x53` |
| 15:3 | R | Slave channel, fixed at 0 |
| 15:4 | R W | Opaque text, first 32 bytes zero-padded in `0x54` and `0x55` |
| 15:5 | R | Filter door open |
| 15:6 | R | Reset cause. Power or pin 0, software 1, watchdog 3. Update resets also report 1 |
| 15:8 | R | Hardware version, `0x57` |
| 15:9 | R | Climate I²C error count, `0x74` |
| 15:10 | R | Current manual level, same value as `2:4` |
| 15:11 | R W | Country, same value as `15:2` |
| 15:12 | R W | Display unit, `0x77`. A valid write changes it only when country is 1 |

[Filter accounting](../../../mcu/apps/purifier/src/storage/filter_mirror.rs) updates time, volume
and PM2.5 statistics every 300 running seconds. Counters above `i32::MAX`
are unavailable. Action `4:1` is absent from the v17 action table and returns
`-4003`. Each locked short touch reaching the lock check requests event `8:1`.
The exact repetition threshold of the stock firmware is unconfirmed.

## Result codes

The table describes OLED replies. [Segment replies](#3c-and-4-lite) differ.

| Result | Meaning |
|---:|---|
| 0 | Accepted or value follows |
| -4001 | Unknown GET property |
| -4002 | Read-only mapped field, 3H PM2.5 SET or 3H filter use SET without a tag |
| -4003 | Unhandled SET or action ID |
| -4004 | Listed value unavailable, required 3H storage unavailable or action rejected |
| -4005 | Invalid type, range or refused setting |

[Service 91](../service-91/README.md#result-codes-and-payload-limits) adds
`-4006` for stale conditional writes. See the [link tests](../../../mcu/crates/link-service/tests/)
and [product replay tests](../../../mcu/apps/purifier/tests/replay.rs) for
synthetic request and response sequences.
