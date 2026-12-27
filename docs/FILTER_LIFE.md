# Filter life

The [3H application](../mcu/apps/purifier/src/storage/filter.rs) tracks weighted
running time, reconciles it with the filter tag and reports remaining life.
The [counter](../mcu/crates/purifier-core/src/filter.rs) and
[accounting service](../mcu/crates/purifier-sensors/src/filter.rs) are reusable.
3H keeps its account in the EEPROM and on the tag, the other four on the tag
alone.

| Profile | Life / used hours on MIIO | Source |
| --- | --- | --- |
| 3H | `4:3` / `4:5` | Recognised EEPROM, with tag reconciliation |
| 4 and 4 Pro | `4:1` / `4:3` | [Filter tag](DRIVER_RFID.md#elite-4-4-pro-and-smartmi), days left on `4:4` |
| Elite | `4:1` / `4:3` | Filter tag |
| Smartmi | `4:3` / `4:5` | Filter tag |

An unavailable value returns `-4004` on GET and is omitted from reports. An
Elite with the [other reader](DRIVER_RFID.md#start-of-the-reader) has none.
Tag identity affects accounting and diagnostics. The
[4 and 4 Pro scenarios](../sim/cortexsim/tests/filter/filter_tag.rs) check
that Auto and Favorite reach the same speed with a valid, absent or unreadable tag.

## Elite, 4, 4 Pro and Smartmi

A filter lasts 8200 hours on Elite, 7000 on 4 and 4 Pro and 3500 on Smartmi, at
the lowest wear. Each second switched on counts, whether the fan turns or not:

| Air-quality band | Weighted seconds per second |
| --- | ---: |
| 0–2, or no reading | 1 |
| 3–4 | 1.5 |
| 5 | 2 |

```text
used_hours = weighted_seconds / 3600
remaining_percent = 100 - used_hours * 100 / life
remaining_percent = (life - used_hours) * 100 / life    on Smartmi
days_left = (life - used_hours) / 24
```

All divisions round down and results below zero count as zero. Without a
readable tag the life and used-hours properties listed above return `-4004`.
On 4 and 4 Pro this also applies to the remaining days at `4:4`. The first time the life
reaches zero sends event `9:5`, on Smartmi `9:1`. The host sets the use on
`10:1`, on Smartmi on `9:2`. On 4 and 4 Pro action `4:1` sets it to zero. The tag
gets the new value with the next scan, which follows at once.

## 3H wear calculation

Each second the filter task checks the fan clock the supervisor actually
applied. Zero drive adds no wear, including during a door stop, stall
backoff, latched fault or update hold. Otherwise the latest fresh
[PM2.5 reading](DRIVER_PMS.md) determines the weight, independent of the
selected fan mode. The second band limit comes from `13:6` when it lies
in 36…114 µg/m³, with a default of 75.

| PM2.5 while running | Class | Weighted seconds per second |
| --- | --- | ---: |
| Missing or at most the second limit | Light | 1 |
| Above the second limit through 150 | Medium | 1.5 |
| Above 150 | Heavy | 2 |

3H v17 accumulates light, medium and heavy passes separately and stores
`a + 3b/2 + 2c`. Rust counts in half-seconds
with saturating arithmetic and saves whole weighted seconds. The one-second
Rust tick is explicit. The original pass duration of one second is
inferred.

[`FILTER_USE` at `0x0244` and `FILTER_MAX_TIME` at `0x0298`](EEPROM_LAYOUT.md)
supply the starting values. The maximum is in hours, valid from 2000 to
6000, with 3500 as the fallback. The calculation uses integer division.

```text
used_hours = weighted_seconds / 3600
remaining_percent = max(max_hours - used_hours, 0) * 100 / max_hours
```

For example, 300 medium-wear seconds add 450 weighted seconds. The reported
hours increase only at a whole-hour boundary. Rust reports zero once the
maximum is reached, where v17 returns −1. A transition to
zero percent queues `event_occured 9 1` on 3H. The wire caps
reported use at 10,000 hours.

## 3H tag reconciliation

An erased 3H filter-use word (`0xFFFFFFFF`) can coexist with a valid settings
marker. Until a readable tag or explicit filter reset establishes wear,
the controller withholds both filter readings and the spent-filter event.
It continues counting appliance runtime and rescanning the tag.

The first readable UID after boot and each change of UID trigger a comparison.
Repeated scans of the same established UID skip this decision. The table describes
the decision when [tag page 8](DRIVER_RFID.md#3h-tag-contents-and-schedule)
can be read.

| Stored UID | Source of weighted seconds |
| --- | --- |
| Different UID | The replacement filter supplies its own use, even if lower. |
| Same UID or erased UID record | Keep the larger of the tag and EEPROM values. |
| Interrupted UID update | Wait for a complete tag read and adopt the tag's use. |

After a readable selection the task records the UID and associates future
write-back with that filter. If page 8 is unreadable on a new selection,
the account retains its use and does not associate a write target. A later
complete scan of that UID can still seed the account. A recognised EEPROM
is required even if a readable tag is available.

When the association changes, the [writer](../mcu/crates/purifier-storage/src/sync/filter_binding.rs)
marks the UID invalid, stores the new UID and use, then marks the UID valid.
Each change requires read-back before the next one. After an interrupted
association the application withholds filter life until it reads the tag.
[Host tests](../mcu/crates/purifier-storage/tests/filter_binding.rs) interrupt
writes at byte boundaries on a synthetic EEPROM. They cannot establish
how a physical cell behaves during loss of power.

## Persistence and reset

Every 300 running seconds the task queues [EEPROM writes](DRIVER_EEPROM.md)
for use, elapsed running time, purified volume, the AQI sum and sample count.
It asks for a fresh tag scan at the same time. The AQI increment is the
current PM2.5 reading or zero when absent. The volume increment is
`300 * CADR / 3600` for the requested speed at that boundary.
A clock matching a [3H reference level](../mcu/crates/profiles/src/lib.rs)
keeps the table's nominal delivery despite rounding to whole Hz. The table
describes the reference unit. Individual EEPROM settings can differ.
At intermediate Auto speeds the [common calculation](../mcu/crates/purifier-core/src/profile.rs)
interpolates between adjacent delivery values. It uses the nearest endpoint
outside the table for positive speeds and zero for a stopped motor.
This is a volume estimate.
These statistics have a separate cadence from the weighted counter.

The [panel reset](PANEL_INPUT.md) clears use and restarts the 300-second
interval on the next filter tick. MIIO `9:1` sets the lifetime in hours.
A write to `9:2` sets used hours from zero through that lifetime, requires
a closed door and a current readable tag, and keeps the existing interval. Both a panel reset
and a use override queue the EEPROM value and request immediate tag
write-back when an associated UID is available. The link's success reply
does not confirm either physical write.

The [filter scenarios](../sim/cortexsim/tests/filter.rs) cover all five
boards. The [3H reader](DRIVER_RFID.md#3h-tag-contents-and-schedule)
can report the UID after a partial read. MIIO `9:2` also requires a
successful read of the use page.

[Accounting tests](../mcu/crates/purifier-sensors/tests/filter.rs) cover
tag and counter policy. The [3H filter simulation](../sim/cortexsim/tests/filter/wear.rs)
covers restored values, the three wear rates, stopped operation, invalid
lifetime and missing storage. The [OLED reference](UI_OLED.md) describes the display.
