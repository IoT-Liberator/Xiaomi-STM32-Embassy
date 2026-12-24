# MIIO properties, actions and events

Start with the model in the [startup announcement](LINK_SERVICE.md#startup).
An address such as `2:1` can mean fault on one purifier and power on another.
Properties, actions and events also use independent namespaces. The [3H v17
cache](../mcu/crates/miio-device/src/mb3.rs) and [other four profiles](../mcu/crates/profiles/src/wire.rs)
share a line parser and [service 91](MIIO_EXTENSIONS.md). The tables describe
the implemented applications. Only the 3H column targets the v17 wire contract.

## Common property lookup

**R** denotes GET and **W** denotes SET. A dash means the profile has no
binding. A listed value can still be unavailable. Bracketed entries mark the
filter fields for which the simulator applications have no computed value.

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
| Filter life (%) | R | 4:3 | [4:1] | 4:1 | 4:1 | [4:3] |
| Used filter hours | R | 4:5 | [4:3] | 4:3 | 4:3 | [4:5] |
| Buzzer preference | R W | 5:1 | 6:1 | 6:1 | 6:1 | 5:1 |
| Brightness | R W | 6:1 | 13:2 | 13:2 | 13:2 | 6:1 |
| Child lock | R W | 7:1 | 8:1 | 8:1 | 8:1 | 7:1 |
| Measured RPM | R | 10:8 | 9:1 | 9:1 | 9:1 | 10:11 |
| Target RPM | R | 10:9 | — | 9:4 | 9:4 | — |
| Filter door open | R | 15:5 | — | 9:6 | 9:6 | — |

The 3H also accepts a direct speed request on `10:8`. Its `15:10` is a
read-only alias of `2:4`. The two favorite addresses of 4 Pro share one
setting. Smartmi `10:10` is readable and
writable but omitted from notifications. Measured speed above 3000 RPM is
unavailable on 3H and Smartmi. The 4 and 4 Pro target reading is limited to
2000 RPM.

- Power, lock and buzzer use `true` or `false`. Mode codes are 0 Auto,
  1 Sleep, 2 Favorite and 3 Manual. Smartmi rejects Manual. Manual levels
  run from 1 to 3. Favorite indices are 0–11 on 4 and 4 Pro, 0–14 elsewhere.
  4 and 4 Pro read 12 when the favorite speed is not in the list.
- Brightness codes 0, 1, 2 mean Bright, Dim, Off on 3H and Smartmi.
  Elite, 4 and 4 Pro use Off, Dim, Bright. The [display unit](UI_OLED.md)
  uses 0/1 for Celsius/Fahrenheit on 3H and 1/2 on all other boards.
- Humidity is a whole percent. Temperature stays in Celsius with one decimal
  place on the wire, regardless of display preference. The accepted readout
  range is −40 to 125 °C on 3H and −30 to 100 °C elsewhere. See the
  [climate sensors](DRIVER_TH.md) and [PM2.5 limits](MIIO_EXTENSIONS.md#particle-readings).
- 3H and Smartmi report one fault in priority order, 2 for a latched stop,
  1 for stall backoff, 3 for the particle sensor or 4 for climate. Elite,
  4 and 4 Pro report 1 for the particle sensor or 2 for climate, with a
  separate stalled-motor event. 4 and 4 Pro add 4 for a missing filter tag. Zero means no listed condition. [Service 91](MIIO_EXTENSIONS.md#faults-and-identity)
  can report several conditions together.
- [app-purifier](../mcu/apps/app-purifier/src/lib.rs) supplies the filter life
  on 4 and 4 Pro from the [filter tag](DRIVER_RFID.md#4-and-4-pro). On Elite and
  Smartmi, and without a readable tag, these reads return `-4004` and do not
  appear in reports. This also prevents a spent-filter transition.

## Additional product properties

| Product | Property | Access | Meaning |
|---|---|---|---|
| Elite, 4 Pro | 3:8 | R | Coarse particle index, 1–100, unitless |
| Elite, 4 Pro | 3:9 | R | Air-quality band, 0–5 |
| 4, 4 Pro | 4:4 | R | Days until the [filter](FILTER_LIFE.md#4-and-4-pro) is worn |
| 4, 4 Pro | 2:5 | R W | Band of the requested speed, 1 up to that of manual level 1, 2 up to level 2, 3 above. It stays when the unit goes off. A write selects Manual at that level, as on 9:9 |
| 4, 4 Pro | 9:2 | R W | Favorite speed, 200–2300 RPM. It need not be in the list. The motor keeps to its own range |
| 4, 4 Pro | 12:1 | R | [Filter tag](DRIVER_RFID.md#4-and-4-pro) UID, last byte first |
| 4, 4 Pro | 12:2, 12:4, 12:5 | R | Tag pages 4, 6 and 7, four hex bytes each. Not in reports |
| 4 Pro | 12:3 | R | Tag page 5 as a decimal number, one digit per byte. A byte that is no ASCII digit counts as 0 |
| 4 | 12:3 | R | Tag page 5, four hex bytes. Not in reports |
| 4, 4 Pro | 9:8 | R | Why the controller started: 0 power, 1 software, 3 watchdog |
| 4, 4 Pro | 9:10 | R W | Dialling code of the country as the host wrote it, −1 before. Saved at EEPROM `0x98`. The original restarts after a write, this firmware has no setting that depends on it |
| 4 Pro | 9:12 | R | Areas in m² for the twelve favorite levels, another list for filters with product number 50 |
| 4, 4 Pro | 11:3 | R | Band of PM2.5 alone, 0–5 |
| 4, 4 Pro | 11:4 | R W | Counts down in seconds from what the host wrote |
| Elite | 2:6, 2:7 | R W | Simulated plasma and UV preferences |
| 4, 4 Pro | 2:6 | R W | Simulated ionizer preference |
| Smartmi | 3:1 | R | [Gas](../mcu/crates/product-inputs/src/gas.rs) reading, 0–500 |
| Smartmi | 15:13 | R W | [Serial gestures](PANEL_INPUT.md#smartmi) enabled |

The original also counts cleaned air on `11:1` and a statistic on `11:2` in its
EEPROM. This firmware does not provide them. `9:8` to `9:12` and service 11 are
not in reports.

The original controllers of Elite, 4 and 4 Pro announce `set_mcu_auto_ota on` at
their start. This firmware does not.

Service 12 values are quoted. Without a tag they read as zeros and are not
reported. The original firmware of both models takes any number on `9:2`.

The auxiliary settings are booleans. The simulated applications never drive
plasma, UV or ionizer outputs. The [coarse index](DRIVER_PMS.md) has no
mass unit and remains separate from PM10.

## Actions and events

| Operation | 3H | Elite | 4 | 4 Pro | Smartmi |
|---|---|---|---|---|---|
| Action, toggle power | 8:1 | 2:1 | 2:1 | 2:1 | — |
| Action, next mode | 8:2 | 9:1 | 9:1 | 9:1 | — |
| Action, next manual level | — | 9:2 | 9:2 | 9:2 | — |
| Event, locked input | 8:1 | 9:2 | 9:2 | 9:2 | 8:1 |
| Event, motor latch | — | 9:1 | 9:1 | 9:1 | — |
| Event, door opening | 9:2 | — | 9:3 | 9:3 | 9:2 |
| Event, grille opening | — | — | 9:4 | 9:4 | — |
| Event, filter spent | 9:1 | [9:5] | [9:5] | [9:5] | [9:1] |

The next-mode action follows the [local cycle](PANEL_INPUT.md). The level
action wraps 3 to 1. Opening events require power on and a transition while
the link is ready. A door already open at identification does not emit an
opening event. A motor event uses the rising edge of the latch. A spent-filter
event requires filter life to reach zero. The [link](LINK_SERVICE.md) queues
up to four ordinary events. Commissioning uses a separate [request](MIIO_EXTENSIONS.md#6-panel-requests).

## 3H v17 compatibility

The 3H profile keeps the v17 property and action IDs. The Rust parser
accepts 32 entries per batch with a 511-byte line limit. The v17 result
buffer held 300 bytes. It sends a snapshot of
up to 20 available properties when reported values change. The entries, in
wire order, are

```text
2:2   2:5   2:4   10:10  3:6   3:7   3:8   2:1   4:3   4:5
7:1   6:1   5:1   12:1   13:1  13:6  14:1  15:9  15:10 15:12
```

The following table supplements the common properties with the 3H's
[EEPROM slots](EEPROM_LAYOUT.md) and v17-specific controls. Stored settings
are read from a recognized image. [Persistence](../mcu/apps/app-3h/src/control/mb3.rs)
validates them before application and schedules writes on change.

| ID | Access | Meaning and storage |
|---|---|---|
| 2:2 | R W | Power, slot `0x3F` |
| 2:4, 2:5 | R W | Combined mode word `0x00`. Auto 0, Sleep 1, levels 1/2/3 encoded as 5/4/2, Favorite 6 |
| 5:1, 6:1, 7:1 | R W | Buzzer, brightness and lock in `0x1D`, `0x1C` and `0x43` |
| 6:6 | R W | Display enable. Off saves the preceding nonzero level in RAM. On restores it or defaults to Bright |
| 9:1 | R W | Filter lifetime, 2000–6000 h, `0x69` |
| 9:2 | R W | Used hours, 0 to lifetime. SET requires a recognized EEPROM and tag. Zero requests [filter reset](FILTER_LIFE.md) |
| 10:1–10:7 | R | Auto steps `10:1` and `10:4`, manual levels 3/2/1 at `10:2`, `10:3`, `10:5`, Sleep `10:6`, Favorite `10:7`. Slots `0x4A` down to `0x45`, then `0x4B` |
| 10:2, 10:3, 10:5–10:7 | W | Speed, 300–2200 RPM. Updates the speed table |
| 10:8 | R W | Measured RPM on GET. SET requests 300–2200 RPM until the mode generation changes, subject to supervision |
| 10:9 | R | Applied clock converted to target RPM |
| 10:10 | R W | Favorite index stored as speed in `0x4B`. For an unlisted speed the controller supplies a valid index in place of v17's sentinel 15 |
| 12:1 | R | Running seconds, `0x0C` |
| 13:1 | R | Purified volume from running time and the speed's CADR, `0x5A` |
| 13:2, 13:3 | R | Mean PM2.5 and sample count from `0x5B` and `0x5C` |
| 13:4 | R | Quoted band limits. Defaults to `"35,75,115,150,250"` |
| 13:5 | R | `"ready"` with a reading, `"waiting"` otherwise |
| 13:6 | R W | Second threshold, 36–114, `0x71` |
| 13:7, 13:8 | R | Waiting flag and band 0–5 |
| 13:9 | R W | AQI heartbeat, 0–65534, retained in RAM |
| 14:1 | R | Filter tag UID, colon-separated hex, last byte first |
| 14:2–14:5 | R | Tag pages 4–7, four colon-separated hex bytes each. Defaults to `"0:0:0:0"` |
| 15:1 | R W | Application value, `0x0D` |
| 15:2, 15:11 | R | Country, `0x53`. Only `15:11` accepts writes |
| 15:3 | R | Slave channel, fixed at 0 |
| 15:4 | R W | Opaque text, first 32 bytes zero-padded in `0x54` and `0x55` |
| 15:5 | R | Filter door open |
| 15:6 | R | Reset cause. Power or pin 0, software 1, watchdog 3. Update resets also report 1 |
| 15:8 | R | Hardware version, `0x57` |
| 15:9 | R | Climate I²C error count, `0x74` |
| 15:10 | R | Current manual level, same value as `2:4` |
| 15:12 | R W | Display unit, `0x77`. A valid write changes it only when country is 1 |

[Filter accounting](../mcu/apps/app-3h/src/filter.rs) updates time, volume
and PM2.5 statistics every 300 running seconds. Counters above `i32::MAX`
are unavailable. Action `4:1` is absent from the v17 action table and returns
`-4003`. Each locked short touch reaching the lock check requests event `8:1`.
The exact repetition threshold of the stock firmware is unconfirmed.

## Result codes

| Result | Meaning |
|---:|---|
| 0 | Accepted or value follows |
| -4001 | Unknown GET property |
| -4002 | Read-only mapped field, 3H PM2.5 SET or 3H filter use SET without a tag |
| -4003 | Unhandled SET or action ID |
| -4004 | Listed value unavailable, required 3H storage unavailable or action rejected |
| -4005 | Invalid type, range or refused setting |

[Service 91](MIIO_EXTENSIONS.md#result-codes-and-payload-limits) adds
`-4006` for stale conditional writes. See the [link tests](../mcu/crates/link-service/tests/front.rs)
and [product replay tests](../mcu/apps/app-purifier/tests/replay.rs) for
synthetic request and response sequences.
