# Filter life

[Filter accounting](../../../mcu/apps/purifier/src/filter/mod.rs) uses
[fresh local measurements](../../../mcu/crates/purifier-core/src/filter.rs)
to classify wear on all seven purifiers. `WearClock` counts whole seconds of applied
drive. A stop cancels the unfinished second. All five OLED boards use
[one account](../../../mcu/apps/purifier/src/filter/account.rs) for the tag.
On 3H the [EEPROM adapter](../../../mcu/apps/purifier/src/storage/filter_mirror.rs)
also restores and persists a UID and its counter.
The [segment panels](#3c-and-4-lite) use independent EEPROM records.

Each [product](../../../mcu/products/purifier/) declares its filter rating
and percentage rounding in `filter_lifetime`. The [common calculation](../../../mcu/crates/purifier-core/src/filter.rs)
takes weighted seconds. Changing a radio map can change how elapsed time
is expressed in hours or days. It cannot change the rated life, round a
counter differently or select an EEPROM codec. See the [substitution tests](../../../mcu/apps/purifier/tests/segmented/filter_usage.rs).

| Profile | Life / usage on MIIO | Source |
| --- | --- | --- |
| 3H | `4:3` / `4:5` hours | Recognised EEPROM, with tag reconciliation |
| 4 and 4 Pro | `4:1` / `4:3` hours | [Filter tag](../../drivers/storage/rfid.md#elite-4-4-pro-and-smartmi), days left on `4:4` |
| Elite | `4:1` / `4:3` hours | Filter tag |
| Smartmi | `4:3` / `4:5` hours | Filter tag |
| 3C, both profiles | `4:1` / `4:3` hours | EEPROM minutes with CRC |
| 4 Lite | `4:1` / `4:3` days | EEPROM seconds, days left on `4:4` |

On OLED profiles the MCU omits unavailable values from reports and returns
`-4004` on GET. An Elite with the [alternate reader](../../drivers/storage/rfid.md#start-of-the-reader)
cannot report filter life.
Tag identity affects accounting and diagnostics. The
[4 and 4 Pro scenarios](../../../sim/cortexsim/tests/filter/filter_tag.rs) check
that Auto and Favorite reach the same speed with a valid, absent or unreadable tag.

## Checking a filter across an MCU update

Record the percentage, **used time in the model's units**, remaining days if
supported and the fault code on both sides of the reset. Compare the filter
identity privately when a reader is fitted. The identity and product fields
in [services 12 and 14](../../drivers/storage/rfid.md) do not include the usage word on
page 8. A matching identity alone cannot prove that the counter survived.

For example, a 4 Pro with 1,650 weighted hours reports 77% and 222 days
left. Any counter below one hour reports 100%, zero whole hours and 291
days. An absent tag gives unavailable values instead. A successful GET of
property `4:1` reads the percentage. Invoking **action** `4:1` on a 4 or
4 Pro resets usage. Never send the action as a diagnostic read.

The [OLED update scenarios](../../../sim/cortexsim/tests/update/filter.rs)
start with a partially used tag, check fresh MIIO replies and verify that
the tag retains even fractional hours. The [Elite receiver](../../../sim/cortexsim/tests/update/receiver.rs)
also receives a complete file. CortexSim runs the application on both sides
of the reset without executing a vendor loader. On the [segment panels](../../../sim/cortexsim/tests/segmented/storage.rs),
the firmware rejects the update request. A separate pin reset exercises
reloading the original usage record from EEPROM.

## Synchronizing the same tag

The five OLED profiles share one [page writer](../../../mcu/crates/purifier-sensors/src/rfid.rs).
On each automatic scan, the larger valid count wins for the current UID.
If the tag is ahead, the account adopts its use and leaves page 8 untouched.
If the account is ahead at a checkpoint, the writer advances the page.
Equal whole seconds preserve any local half-second and require no write.
An erased word, a failed read or a different UID cannot authorize that update.
A readable replacement starts with its own use.

Only a reset or an explicit used-hours command may reduce the same tag's
counter. The request belongs to one UID and one closed-door interval.
A failed selection before writing can recover in the reader's existing
reset cycle. Once a write has been attempted, a lost acknowledgement or
readback requires a fresh observation. The reader never replays the reduction.

Elite, 4, 4 Pro and Smartmi remember the most recent UID and its use in RAM
across a door opening. After a cold start they rely on the tag. A valid low
counter can therefore still appear as a fresh filter when no higher record
is available. The [3H EEPROM mirror](#3h-tag-reconciliation) can preserve a
higher record across a restart. Neither scheme recovers lost historical seconds
from a percentage.

The [checkpoint scenarios](../../../sim/cortexsim/tests/filter/checkpoint.rs)
restore 5,940,123 seconds on the same simulated tag after a low initial read.
They check the page, write count and MIIO replies, including an explicit
reduction across a reader reset and refusal with the door open.

## Shared wear calculation

Zero drive adds no wear, including during a door stop, stall backoff, latched
fault or update hold. Each running second uses the higher of the local
PM2.5 and coarse bands from [the common thresholds](auto-curve.md).
A held radio reading, an external observation and a custom curve cannot
change the wear class.

The shared clock compares the low 32 bits of milliseconds in modular order.
A reading just before the last charged boundary cannot advance it. The next
valid reading still uses that boundary, preserving any fractional second.
This also allows a running interval to span a wrap of the low word. The
[clock tests](../../../mcu/crates/purifier-core/tests/filter.rs) cover both cases.
The [tag tests](../../../mcu/apps/purifier/src/filter/tests.rs) check that
extra control passes cannot trigger a premature 300-second checkpoint.

| Air-quality band | Weighted seconds per second |
| --- | ---: |
| 0–2, or no reading | 1 |
| 3–4 | 1.5 |
| 5 | 2 |

For PM2.5 alone, the transitions are above 55 and above 150 µg/m³.
For a valid coarse index they are above 24 and above 41. The 3H
keeps the writable threshold at `13:6` for the original radio properties.
That setting does not change Auto, the lamp bands or filter wear.

## 3C and 4 Lite

The [shared wear counter](../../../mcu/crates/purifier-core/src/filter.rs) accumulates
weighted half-seconds during motor drive. The [radio projection](../../../mcu/apps/purifier/src/filter/numeric_usage.rs)
reports whole hours or days. The [storage codec](eeprom-layout.md#3c-and-4-lite)
converts the counter to whole minutes on 3C and whole seconds on 4 Lite.
With a verified starting record the controller saves use after an hour
of wear or on power-off if the completed minute changed. The [startup checks](../../drivers/storage/eeprom.md#3c-and-4-lite)
keep filter use independent of preference validity.

| Profile | Remaining percent, integer division | Reporting boundary |
| --- | --- | --- |
| 3C | `(max(210000 - minutes, 0) + 1050) / 2100` | 1050 and 1051 minutes both report 17 hours. Life rounds to 100% and 99% respectively |
| 4 Lite | `max(6984 - hours, 0) * 100 / 6984` | 698 and 699 hours give 90% and 89%. 3492 and 3493 hours give 50% and 49% |

These boundaries come from running the original applications in CortexSim
with synthetic records. They describe the reporting rules. The candidate
uses the shared wear bands above. Equivalence of the wear rate over a
filter's lifetime remains unverified.

3C starts from zero use if its record fails validation. It leaves those
bytes untouched and rejects the remote filter reset. On 4 Lite, `4:3`
reports whole days up to 1000 and `4:4` returns `max(291 - days, 0)`.
An erased counter reads as exhausted (0%, 1000 days used, 0 left).
The 4 Lite action `4:1` resets usage and queues a verified write when
the prior record had two matching reads. A reset during startup takes
precedence over the incoming counter. Only that explicit request can
lower a saved value, and it applies to a single checkpoint. The
[packed scenarios](../../../sim/cortexsim/tests/segmented/storage.rs)
check the units, reset, rounding and inconsistent reads.

On 4 Lite, a checkpoint that crosses 2²⁴ seconds changes both EEPROM
pages in the 16-byte page model. If the low three bytes were written
first, a restart could show a new filter after 194 days of weighted use.
The [storage driver](../../drivers/storage/eeprom.md#3c-and-4-lite) marks
the record incomplete before that carry and verifies each stage. On
restart with the marker, the controller reports unknown usage using the
exhausted values above and sets bit 5 of `91:3`. Only an explicit reset
can replace that incomplete record. Simulation covers interruptions
between completed writes. The physical page geometry is unconfirmed.

## Elite, 4, 4 Pro and Smartmi

The nominal life at base wear is 8200 hours on Elite, 7000 on 4 and
4 Pro, and 3500 on Smartmi.

```text
used_hours = weighted_seconds / 3600
remaining_percent = 100 - used_hours * 100 / life
remaining_percent = (life - used_hours) * 100 / life    on Smartmi
days_left = (life - used_hours) / 24
```

All divisions round down and results below zero count as zero. Before
a successful scan the life and used-hours properties listed above return
`-4004`. On 4 and 4 Pro this also applies to the remaining days at `4:4`.
A [subsequent reader outage](../../../sim/cortexsim/tests/filter/checkpoint.rs)
keeps the known account readable while revoking write access. Opening
the door requires a new selection. The first time the life
reaches zero sends event `9:5`, on Smartmi `9:1`. The host sets the use on
`10:1`, on Smartmi on `9:2`. On 4 and 4 Pro action `4:1` sets it to zero. The tag
gets the new value with the next scan, which follows at once.

## 3H wear calculation

3H v17 accumulates light, medium and heavy passes separately and stores
`a + 3b/2 + 2c`. Rust counts in half-seconds
with saturating arithmetic and saves whole weighted seconds. The one-second
Rust tick is explicit. The original pass duration of one second is
inferred.

[`FILTER_USE` at `0x0244` and `FILTER_MAX_TIME` at `0x0298`](eeprom-layout.md)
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

Every complete scan compares the tag with the current account. A higher
reading on the same UID also advances the EEPROM mirror. The table describes
the decision when [tag page 8](../../drivers/storage/rfid.md#3h-tag-contents-and-schedule)
can be read.

| Stored UID | Source of weighted seconds |
| --- | --- |
| Different UID | The replacement filter supplies its own use, even if lower. |
| Same UID or erased UID record | Keep the larger of the tag and EEPROM values. |
| Interrupted UID update | Wait for a complete tag read and adopt the tag's use. |

After a readable selection the task records the UID and associates future
write-back with that filter. If page 8 is unreadable on a new selection,
the account retains its use and does not associate a write target. A later
complete scan of that UID can still seed the account. The mirror requires a recognised EEPROM. With no valid mirror a readable
tag supplies its own counter, as on a board without a mirror. A blank
image alone supplies no filter reading.

When the association changes, the [writer](../../../mcu/crates/purifier-storage/src/sync/filter_binding.rs)
marks the UID invalid, stores the new UID and use, then marks the UID valid.
Each change requires read-back before the next one. After an interrupted
association the application withholds filter life until it reads the tag.
[Host tests](../../../mcu/crates/purifier-storage/tests/filter_binding.rs) interrupt
writes at byte boundaries on a synthetic EEPROM. They cannot establish
how a physical cell behaves during loss of power.

## Persistence and reset

On 3H every 300 running seconds the control task queues [EEPROM writes](../../drivers/storage/eeprom.md)
for use, elapsed running time, purified volume, the AQI sum and sample count.
It asks for a fresh tag scan at the same time. The AQI increment is the
current PM2.5 reading or zero when absent. The volume increment is
`300 * CADR / 3600` for the requested speed at that boundary.
The [3H delivery table](../../../mcu/products/purifier/mb3/motor.rs) uses nominal RPM.
The timer's whole-Hz conversion does not change the estimate. Individual
EEPROM settings can differ from the reference unit.
At intermediate Auto speeds the [common calculation](../../../mcu/crates/purifier-core/src/profile.rs)
interpolates between adjacent delivery values. It uses the nearest endpoint
outside the table for positive speeds and zero for a stopped motor.
This is a volume estimate.
These statistics have a separate cadence from the weighted counter.

The [4, 4 Pro and Smartmi counters](../../../mcu/apps/purifier/src/outputs/account.rs)
use 300 seconds switched on. At that boundary the volume estimate uses
the drive applied in the current pass. Only a fresh local PM2.5 reading
increments the sample count, including a measured zero. A reading held
for the radio cannot enter the mean.

On 3H the [panel reset](controls.md) clears use and restarts the 300-second
interval. MIIO `9:1` sets the lifetime in hours.
A write to `9:2` sets used hours from zero through that lifetime, requires
a closed door and a current readable tag, and keeps the existing interval. Both a panel reset
and a use override queue the EEPROM value and request immediate tag
write-back when an associated UID is available. The link's success reply
does not confirm either physical write.

The [filter scenarios](../../../sim/cortexsim/tests/filter.rs) cover all five
OLED boards. The [3H reader](../../drivers/storage/rfid.md#3h-tag-contents-and-schedule)
can report the UID after a partial read. MIIO `9:2` also requires a
successful read of the use page.

[Application tests](../../../mcu/apps/purifier/src/filter/tests.rs) check
replacement, write authorization and rounding. [Accounting tests](../../../mcu/crates/purifier-sensors/tests/filter.rs)
cover the underlying tag and counter policy. The [3H filter simulation](../../../sim/cortexsim/tests/filter/wear.rs)
covers restored values, the three wear rates, stopped operation, invalid
lifetime and missing storage. The [OLED reference](oled.md) describes the display.
