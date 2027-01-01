# EEPROM layouts by purifier

The [EEPROM driver](../../drivers/storage/eeprom.md) distinguishes the physical page from the logical record. Only the 3H has a confirmed 32-byte page.
The [3C and 4 Lite layouts](#3c-and-4-lite) use sparse records. A byte offset can mean very different things on different
boards. For example, `0x0020` holds a marker on 3H, 4 and 4 Pro but the
buzzer setting on Elite. At `0x02E0` the 3H stores a temperature display
unit and Smartmi stores gas history. Select the [product's record layout](../../../mcu/products/purifier/storage.rs)
before interpreting a buffer.

The [segment layouts](../../../mcu/products/purifier/segments.rs) give both
3C profiles a brightness range of 0–8 and the 4 Lite a range of 0–2.
The [OLED controls](../../../mcu/products/purifier/protocol.rs) also use 0–2.
The [settings codec](../../../mcu/crates/purifier-storage/src/layout/settings.rs)
applies the polarity of the stored field. Changing the motor calibration
leaves the brightness range and storage encoding intact.

| OLED profile | Codec and fields | Verified read region | Bytes per pass | Logical slots |
| --- | --- | --- | ---: | ---: |
| [3H](#1-3h-device-and-addressing) | [v17 word map](../../../mcu/crates/purifier-storage/src/layout/full_records.rs) | `0x0000…0x1FFF` | 8192 | 34 |
| [Elite](#elite) | [Startup slots](../../../mcu/crates/purifier-storage/src/layout/meb1.rs) | `0x0000…0x016F` | 368 | 15 |
| [4 and 4 Pro](#4-and-4-pro) | [Shared map](../../../mcu/crates/purifier-storage/src/layout/mb5_vb4.rs), separate RPM tables | `0x0000…0x00FF` | 256 | 42 |
| [Smartmi](#smartmi) | [Single-byte settings and six gas words](../../../mcu/crates/purifier-storage/src/layout/za1.rs) | `0x0000…0x02FF` | 768 | 64 |

Offsets are byte addresses. Multi-byte scalars are little-endian.
[Layout](../../../mcu/crates/purifier-storage/src/layout.rs) rounds the read
length to a 16-byte boundary. The logical slot count includes gaps
through the last index. Smartmi power occupies slot `0x3F`. The table
describes the buffers used by the firmware. Physical capacity requires
separate evidence. Device-specific values are excluded from this reference.

## 1. 3H device and addressing

The 3H uses an 8192-byte 24C64-class device on I2C1 (PB6/PB7, 100 kHz,
address `0x50`). See the [3H pin map](../../boards/purifier/ac-m6-b01.md). An address in
v17 is `page * 32 + offset`. v17 finds the address of a slot ID in a table.
It probably has 120 entries, for IDs `0x00…0x77`. v17 does not check the
index. Sections 2 to 4 list every slot with a place of its own.

57 entries resolve to page `0xFF`, offset zero (`0x1FE0`). Slot `0x1D`
uses that address for the buzzer. The other 56 are parked there. No
whole-device CRC has been identified in v17.

## 2. 3H typed fields

Each numeric entry is a four-byte word. H marks a confirmed role and
address, M a confirmed location with some context-dependent interpretation.
The last column describes 3H v17 and, where available, the Rust
application's interpretation.

| Address | Len | Slot | Field | Conf. | Interpretation or range |
|---|---|---|---|---|---|
| `0x0020` | 16 | – | `MARKER` | H | v17 reads 16 bytes at the start and compares 15 with the model text. Rust requires `smartmi_air_ma4` + NUL |
| `0x0040` | 4 | `0x00` | `MODE` | M | 0 Auto, 1 Sleep, 2/4/5 Manual levels 3/2/1, 6 Favorite |
| `0x0048` | 4 | `0x0C` | `USE_TIME` | M | v17 adds 300 per 300 running passes, Rust counts seconds of applied motor drive |
| `0x004C` | 4 | `0x0D` | `APP_EXTRA` | M | Exposed to the app, purpose unknown |
| `0x0050` | 4 | `0x1C` | `LED_LEVEL` | H | 0…2 |
| `0x0058` | 4 | `0x74` | `I2C_RECOVERIES` | H | Incremented after more than four consecutive bus errors, then saved |
| `0x01E0` | 4 | `0x3F` | `RUN_STATE` | H | 1 = use time, volume and AQI samples accumulate |
| `0x01E4` | 4 | `0x41` | `STORED_VERSION` | H | v17 compares it with its own version (17) at the start and rewrites it |
| `0x01E8` | 4 | `0x43` | `CHILD_LOCK` | H | 0…1 |
| `0x01F0` | 4 | `0x53` | `COUNTRY` | M | code mapping unknown |
| `0x01F4` | 4 | `0x71` | `AQI_THRESHOLD_GOOD_H` | H | Second limit of the original MIIO reporting table, 36…114, default 75. In Rust, `13:6` changes radio reporting only. Auto, default lamps and wear use shared bands |
| `0x01F8` | 4 | `0x73` | `LED_STATE` | M | Display on or off, apart from `LED_LEVEL` |
| `0x0200…0x0214` | 6 × 4 | `0x45…0x4A` | `LEVEL_SPEED[0…5]` | H | 300…2200 RPM in the Rust adapter |
| `0x0218` | 4 | `0x4B` | `FAVORITE_SPEED` | H | 300…2200 RPM in the Rust adapter |
| `0x0244` | 4 | `0x59` | `FILTER_USE` | H | `a + 3b/2 + 2c` weighted seconds, divided by 3600 for hours |
| `0x0248` | 4 | `0x5A` | `PURIFY_VOLUME` | M | Rust uses the CADR table |
| `0x024C` | 4 | `0x5B` | `AQI_SUM` | H | – |
| `0x0250` | 4 | `0x5C` | `AQI_SAMPLES` | H | – |
| `0x0298` | 4 | `0x69` | `FILTER_MAX_TIME` | H | Hours, for the remaining life. 2000…6000, default 3500 |
| `0x02A0` | 16 | `0x54` | `COLA0` | M | "Cola0", opaque, may identify the device |
| `0x02C0` | 16 | `0x55` | `COLA1` | M | "Cola1", opaque |
| `0x1FE0` | 4 | `0x1D` | `BEEP_STATE` | H | Read at boot, shared with all parked slots |

The [settings record adapter](../../../mcu/apps/purifier/src/storage/settings/records.rs)
keeps the original nominal RPM in storage and MIIO. The [calibration
adapter](../../../mcu/apps/purifier/src/storage/settings/calibration.rs) applies
validated values in RPM within the motor envelope. Level 0 supplies Sleep.
Levels 1, 3 and 4 supply the three Manual settings. All six levels supply
the custom Sleep curve. [AutoCurve](auto-curve.md) scales the common
response between levels 0 and 5 in RPM. The wire order `10:1…10:6`
reverses the EEPROM level order. Favorite uses `10:7`. TIM5 converts a
390 RPM command to 97 Hz.

The v17 SET reply confirms one writable word in the allowed range. Hosts
can write several levels in sequence. The motor adopts the six levels
together only when they are ordered after clamping. An incomplete update
leaves the last usable table active for this boot. On the next boot the
factory table applies if the stored levels are still out of order. GET
returns the stored RPM, so use `91:30` to check the active curve.

The [simulator case](../../../sim/cortexsim/tests/curve/curve_settings.rs) sets
Sleep to 600 RPM, then writes 1301 RPM ahead of a fixed 1300 RPM level.
At zero PM2.5 it checks 150 Hz before reset, 97 Hz after reset and 150 Hz
after correcting the first level to 1299 RPM.

The last accepted edit of Favorite in a single SET batch wins. A preset
(`10:10`) selects its listed RPM. A subsequent custom speed (`10:7`) replaces
it, including after restart. The stored word is the nominal RPM. Read
`10:7` for the exact value because `10:10` always returns a valid preset.

## 3. 3H aliases

| Alias | Address | Slot | Overlaps |
| --- | --- | --- | --- |
| `DATA_RESET` | `0x02A0` | `0x75` | Bytes 0–3 of `COLA0` |
| `SUBMODE` | `0x02A4` | `0x76` | Bytes 4–7 of `COLA0` |
| Parked slots | `0x1FE0` | 56 IDs | `BEEP_STATE` |

The application maps MIIO `15:4` to the two 16-byte COLA ranges, so changing
that string can change the overlapping bytes. It never writes the aliases
as separate settings. Their independent meaning in v17 remains uncertain.

## 4. Other 3H regions

The slot table maps these regions too. Single slots are taken as four bytes
long, as every slot of proven width is, but for the two 16-byte strings.
The application uses two of the words, at `0x0240` and `0x02E0`.

| Address | Len | Slots | What is known |
|---|---|---|---|
| `0x0044` | 4 | `0x01` | Unknown |
| `0x0054` | 4 | `0x1E` | Unknown |
| `0x0060` | 384 | `0x21…0x2C` | Twelve 32-byte pages, one slot each. Internal structure unknown. |
| `0x01EC` | 4 | `0x44` | Unknown |
| `0x0220` | 28 | `0x4C…0x52` | Seven unknown words after the speeds |
| `0x0240` | 4 | `0x57` | Read-only hardware version in the application cell map |
| `0x0260` | 24 | `0x5D…0x62` | Six words whose range v17 checks at boot. Defaults 81000 and 28800 correspond to 22:30 and 08:00 if interpreted as seconds of day. Schedule semantics remain unconfirmed. |
| `0x0280` | 24 | `0x63…0x68` | Unknown |
| `0x02E0` | 32 | `0x77` | First four bytes used for display unit by the application, remainder reserved |

## 5. 3H reference boot behaviour

At the start stock reads 16 bytes at `0x0020` and compares the first 15
with the model text. On a failed read or a mismatch it writes
the marker and initializes fields to defaults. It also checks individual
fields and can replace invalid values. Observed defaults include 75 for
the second air-quality limit and 3500 hours for filter life.

Stock compares the stored version at `0x01E4` with 17 and can rewrite fields
during migration. The exact migration set and default ordering remain
uncertain. Rust requires the complete marker including NUL. It leaves the
marker and stored version unchanged, and does not initialize an unrecognised
3H image.

## 6. 3H filter identity

Stock v17 retains the selected UID in RAM. The Rust application stores
seven UID bytes at `0x0400…0x0406` and a validity byte `0x5A` at `0x0407`.
These two words fall outside the v17 slot map. They associate the
[wear counter](filter-life.md) with the last readable filter. The
[RFID reader](../../drivers/storage/rfid.md) handles tag pages separately.

When a different filter is saved, the writer first verifies the existing UID
record with its validity byte set to `0`. It then verifies the new UID and the
use at `0x0244` before restoring `0x5A`. An interrupted record is recovered
from the next complete tag read. A stock image with eight erased bytes still
starts from its stored use. The UID record remains compatible with existing
3H images, and periodic use writes for the same filter still write only
`0x0244`.

## 7. 3H application writes

The [live cell map](../../../mcu/crates/purifier-storage/src/layout/full_records.rs) contains 34
aligned words including the two UID words. The hardware version at `0x0240`
is read-only. The first word at `0x02E0` holds the display unit. The
3H MIIO property `15:12` accepts 0 or 1 and changes this field only when
the country value is 1.

The [shared OLED writer](../../../mcu/apps/purifier/src/storage/eeprom.rs) saves changed settings, speed
values, filter statistics and other mapped values as individual verified
words. A panel factory reset uses the same path for changed settings.
The writer wakes on a change and yields 5 ms between fields for other bus
users. A five-second idle wake checks for unresolved writes. Ordered
identity and wear updates retain their own readback sequence.

Filter wear accrues only with applied drive. At a running checkpoint the
active [CADR curve](../../../mcu/crates/purifier-core/src/profile.rs) gives
the airflow at the requested nominal RPM. The powered-time counters use
the last applied RPM. Both calculations truncate the interpolated delivery
to whole m³/h, then the volume to whole m³. A missing curve contributes
no volume. The UID mirror concerns persistence. The [product declaration](../../../mcu/products/purifier/catalogue.rs)
sets the filter lifetime and rounding rule. A mapped lifetime preference
can override the default hours.

## Elite, 4, 4 Pro and Smartmi layouts

The [layout codec](../../../mcu/crates/purifier-storage/src/layout.rs) checks the
marker where available and selects the field map. [`Stored`](../../../mcu/crates/purifier-storage/src/layout/settings.rs)
decodes recognised fields independently and encodes changes relative to
the preceding settings. [Application storage](../../../mcu/apps/purifier/src/storage/settings.rs)
requests counters, display units and country codes by property. It stages
gas checkpoints and delegates [write verification](../../../mcu/crates/purifier-storage/src/sync.rs)
to the shared storage service.
Unknown values retain the caller's defaults in RAM without being rewritten
on load.

### Elite

| Address | Width | Setting |
| --- | ---: | --- |
| `0x0000` | 1 | Power |
| `0x0001` | 1 | Mode, 0 Auto, 1 Sleep, 2 Favorite, 3 Manual |
| `0x0002` | 1 | Favorite index 0…14 |
| `0x0003` | 1 | Manual level 1…3 |
| `0x0020` | 1 | Buzzer |
| `0x0040` | 1 | Brightness, 0 off through 2 bright |
| `0x0060` | 1 | Child lock |
| `0x0080`, `0x0081` | 1 each | UV and plasma requests |
| `0x0120` | 20 | Serial field, read-only |
| `0x0160` | 1 | 0 with plasma also in Sleep, otherwise 1 |

Each of the first four fields is written independently. The display unit
is volatile. Additional preserved fields occupy `0x00C0`, `0x00E0`,
`0x0100` and `0x0140`.

### 4 and 4 Pro

The required marker at `0x0020` is `smartmi_air_va2` followed by NUL.
The shared array `FOUR_ADDRESSES` includes all 42 positions. Only fields
with identified boundaries are exposed for updates. Slot numbers here are
decimal.

| Slot | Address | Width | Setting |
| ---: | --- | ---: | --- |
| 0 | `0x0040` | 1 | Auto 0, Sleep 1, Manual levels 1/2/3 encoded as 5/4/3, Favorite 6 |
| 1 | `0x0044` | 4 | Buzzer |
| 5 | `0x004C` | 4 | Power |
| 7 | `0x0054` | 4 | Child lock |
| 15 | `0x0074` | 4 | Favorite RPM |
| 23 | `0x0098` | 4 | Country |
| 27 | `0x00A0` | 4 | Filter use of the original firmware. This firmware keeps it on the tag |
| 28 | `0x00A4` | 4 | Cleaned air in m³ |
| 29, 30 | `0x00A8`, `0x00AC` | 4 each | Sum and number of the PM2.5 samples |
| 34 | `0x00C0` | 4 | Brightness, 0 off through 2 bright |
| 35 | `0x00C4` | 4 | Ionizer request |
| 37 | `0x00E0` | 20 | Serial field, read-only |
| 40 | `0x00D4` | 4 | Temperature display unit, 1 Celsius or 2 Fahrenheit |

The manual level is stored only as part of Manual mode. Slot 15 stores the
speed corresponding to the requested index. Index 6 means 1450 RPM on 4
and 1280 RPM on 4 Pro. The two 4 Pro properties `9:5` and `15:1` share this
field. Slots assigned to `0x1FE0` are outside the mapped prefix.

### Smartmi

| Address | Width | Setting |
| --- | ---: | --- |
| `0x0040` | 1 | Mode, 0 Auto, 1 Sleep, 2 Favorite |
| `0x0044` | 1 | Favorite index 0…14 |
| `0x0045` | 1 | Gesture enable |
| `0x0046` | 1 | Buzzer |
| `0x0048` | 4 | Seconds switched on |
| `0x01E0` | 1 | Power |
| `0x0248` | 4 | Cleaned air in m³ |
| `0x024C`, `0x0250` | 4 each | Sum and number of the PM2.5 samples |
| `0x02A4` | 1 | Brightness, 0 bright through 2 off |
| `0x02E0…0x02F7` | 24 | Six little-endian gas estimator words |

The gas record fits one 32-byte driver write window. Its slot order is
`0x3A…0x3E`, then `0x38`. The physical page size remains unknown.
The application checkpoints it on a power-off transition after a valid
[gas sample](../../drivers/sensors/climate.md#smartmi-gas-compensation). Child lock and display
unit are volatile. The adjacent handoff bytes at `0x0047` and `0x0060`
remain untouched.

## 3C and 4 Lite

The [3C](../../../mcu/products/purifier/three_c.rs) and [4 Lite](../../../mcu/products/purifier/rmb1/mod.rs) declarations select the
[record map](../../../mcu/crates/purifier-storage/src/sparse.rs). The controller
starts off, even if an original power record requests a start. It never
rewrites that record, so a return to the original firmware can restore
its own power request. See the [startup rules](../../drivers/storage/eeprom.md#3c-and-4-lite).

| Setting | 3C mb4 and mb4a | 4 Lite rmb1 |
| --- | --- | --- |
| Mode (0 Auto, 1 Sleep, 2 Favorite) | `0xA0` | `0x0B` |
| Buzzer (0 or 1) | `0x20` | `0x0C` |
| Brightness | `0x60`, 0…8 | `0x11`, 0…2 |
| Favorite | `0x100`, 300…2200 RPM, two bytes | `0x12`, index 0…14 |
| Child lock (0 or 1) | Volatile | `0x15` |
| Temperature unit | Unavailable | `0x18`, 1 Celsius or 2 Fahrenheit |
| [Filter use](filter-life.md#3c-and-4-lite) | `0xE0`, four bytes of minutes | `0x0D`, four bytes of seconds |

Payloads are one byte unless specified. Each 3C record ends with the
little-endian CRC-16/XMODEM of the payload, including the filter counter.
The candidate leaves the factory initialization pattern untouched.
4 Lite has no trailing checksum on these records. In simulation the
original firmware reset its counter with one four-byte write from
`0x0D` through `0x10`. The [candidate](../../../mcu/crates/purifier-storage/src/sparse/filter.rs)
splits a reset at `0x10`. An [advancing counter](../../drivers/storage/eeprom.md#3c-and-4-lite)
that carries into the last byte also needs an intermediate marker.
The physical page boundary still needs confirmation.

In simulation the original 4 Lite wrote the lock byte but restarted
unlocked. This agrees with the power-cycle behavior in [Xiaomi’s 4 Lite
FAQ](https://www.mi.com/global/support/faq/details/KA-691592/). This firmware
restores the lock with valid preferences. For local unlock, see
[panel input](controls.md#3c-and-4-lite) and the FAQ’s child lock
instructions. Holding Mode for seven seconds unlocks the 4 Lite. It
leaves the power request and mode unchanged.

## Verification

[Segment scenarios](../../../sim/cortexsim/tests/segmented/storage.rs) exercise
the sparse maps, including retained lock and filter units on synthetic
EEPROM images. [Layout tests](../../../mcu/crates/purifier-storage/tests/layout.rs) and
[settings tests](../../../mcu/crates/purifier-storage/tests/settings.rs) use synthetic
images to check exact byte changes and preservation of adjacent fields.
The [3H address test](../../../mcu/crates/purifier-storage/tests/full_records.rs) checks the
cells of the firmware against sections 2 to 4. The
[3H capture tests](../../../mcu/crates/purifier-storage/tests/captured_image.rs) read a
local image. Name the file in `AP3H_EEPROM_IMAGE` and run
`cargo test -p purifier-storage --test captured_image -- --nocapture` in `mcu/`.
Without the variable they print `SKIP`. With a file that is missing they
fail. Captures are excluded from the repository.
