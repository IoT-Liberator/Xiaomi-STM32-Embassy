# EEPROM layouts by purifier

All five products use the [same EEPROM transport](DRIVER_EEPROM.md) with
32-byte pages. A byte offset can mean very different things on different
boards. For example, `0x0020` holds a marker on 3H, 4 and 4 Pro but the
buzzer setting on Elite. At `0x02E0` the 3H stores a temperature display
unit and Smartmi stores gas history. Select the [board profile](PURIFIER_PROFILES.md)
before interpreting a buffer.

| Profile | Codec and fields | Verified read region |
| --- | --- | --- |
| [3H](#1-3h-device-and-addressing) | [`eeprom-3h`](../mcu/crates/eeprom-3h/src/lib.rs) | `0x0000…0x1FFF` |
| [Elite](#elite) | [`Layout::new(Model::Meb1)`](../mcu/crates/product-inputs/src/nv.rs) | `0x0000…0x016F` |
| [4 and 4 Pro](#4-and-4-pro) | Same 42 address positions, separate RPM tables | `0x0000…0x00FF` |
| [Smartmi](#smartmi) | Single-byte settings and six gas words | `0x0000…0x02FF` |

Offsets are byte addresses. Multi-byte scalars are little-endian. [`app-purifier`](../mcu/apps/app-purifier/src/storage.rs)
rounds each mapped prefix up to the next 16-byte boundary.
The prefix size does not establish physical capacity. Device-specific
values are excluded from this reference.

## 1. 3H device and addressing

The 3H uses an 8192-byte 24C64-class device on I2C1 (PB6/PB7, 100 kHz,
address `0x50`). See the [3H pin map](PINMAP_AC-M6-B01.md). The reference
routines `0x080235F4` and `0x080236C2` use `page * 32 + offset`.
The v17 writer at `0x080166FA` resolves queued slot IDs through a RAM
table at `0x20000078`. Its inferred 120 entries cover IDs `0x00…0x77`.
The [slot map](../mcu/crates/eeprom-3h/src/slot.rs) reproduces these
locations from the initialised reference image.

57 entries resolve to page `0xFF`, offset zero (`0x1FE0`). Slot `0x1D`
uses that address for the buzzer. `Slot::is_parked` identifies the other
56 aliases. No whole-device CRC has been identified in v17.

## 2. 3H typed fields

The [field catalogue](../mcu/crates/eeprom-3h/src/fields.rs) and
[`Record`](../mcu/crates/eeprom-3h/src/record.rs) describe the v17 image.
Each numeric entry is a four-byte word. H marks a confirmed role and
address, M a confirmed location with some context-dependent interpretation.
Code addresses refer to 3H v17. The last column also records the Rust
application's interpretation where available.

| Address | Len | Slot | Field (`fields::…`) | Type | Conf. | Reference evidence | Interpretation or range |
|---|---|---|---|---|---|---|---|
| `0x0020` | 16 | – | `MARKER` | `Marker` | H | init `0x08016E8C` reads 16 bytes (`0x08016F3A`), compares 15 with the model text | Rust requires `smartmi_air_ma4` + NUL |
| `0x0040` | 4 | `0x00` | `MODE` | `Mode` | M | setter `0x08018334` | 0 Auto, 1 Sleep, 2/4/5 Manual levels 3/2/1, 6 Favorite |
| `0x0048` | 4 | `0x0C` | `USE_TIME` | `UseTime` | M | setter `0x08018FE4`. Task `0x0800F274` adds 300 per 300 running passes (`0x0800F344`) | Rust counts seconds |
| `0x004C` | 4 | `0x0D` | `APP_EXTRA` | `AppExtra` | M | setter `0x08018F64` | – |
| `0x0050` | 4 | `0x1C` | `LED_LEVEL` | `LedLevel` | H | setter `0x08018998` | 0…2 |
| `0x0058` | 4 | `0x74` | `I2C_RECOVERIES` | `I2cRecoveries` | H | incremented at `0x08021368`/`0x08021408` after more than four consecutive bus errors, saved through `0x08018050` | – |
| `0x01E0` | 4 | `0x3F` | `RUN_STATE` | `RunState` | H | getter `0x080184EA`. 1 = the periodic task accumulates use time, volume, AQI samples | – |
| `0x01E4` | 4 | `0x41` | `STORED_VERSION` | `StoredVersion` | H | init compares with the firmware's own version (17) and rewrites | – |
| `0x01E8` | 4 | `0x43` | `CHILD_LOCK` | `ChildLock` | H | setter `0x08019070` | 0…1 |
| `0x01F0` | 4 | `0x53` | `COUNTRY` | `Country` | M | setter `0x08019128` | code mapping unknown |
| `0x01F4` | 4 | `0x71` | `AQI_THRESHOLD_GOOD_H` | `AqiThreshold` | H | setter `0x080180CC` | 36…114, default 75 |
| `0x01F8` | 4 | `0x73` | `LED_STATE` | `LedState` | M | setter `0x08018A40` | – |
| `0x0200…0x0214` | 6 × 4 | `0x45…0x4A` | `LEVEL_SPEED[0…5]` | `Speed` | H | setter `0x08018514` | 300…2200 RPM in the Rust adapter |
| `0x0218` | 4 | `0x4B` | `FAVORITE_SPEED` | `Speed` | H | setter `0x08018890` | 300…2200 RPM in the Rust adapter |
| `0x0244` | 4 | `0x59` | `FILTER_USE` | `FilterUse` | H | setter `0x08018C50` stores `a + 3b/2 + 2c` weighted seconds, divided by 3600 at `0x08018CC4` | – |
| `0x0248` | 4 | `0x5A` | `PURIFY_VOLUME` | `PurifyVolume` | M | setter `0x08018D44` | Rust uses the CADR table |
| `0x024C` | 4 | `0x5B` | `AQI_SUM` | `AqiSum` | H | `0x08018DA8` | – |
| `0x0250` | 4 | `0x5C` | `AQI_SAMPLES` | `AqiSamples` | H | `0x08018DA8` | – |
| `0x0298` | 4 | `0x69` | `FILTER_MAX_TIME` | `FilterMaxTime` | H | hours, used by `0x08018CC4` (remaining life) | 2000…6000, default 3500 |
| `0x02A0` | 16 | `0x54` | `COLA0` | `Opaque16` | M | `0x08019354` ("Cola0") | opaque, may identify the device |
| `0x02C0` | 16 | `0x55` | `COLA1` | `Opaque16` | M | `0x080193D8` ("Cola1") | opaque |
| `0x1FE0` | 4 | `0x1D` | `BEEP_STATE` | `BeepState` | H | setter `0x08018AE8`, read at boot | shared with all parked slots |

The [3H adapter](../mcu/apps/app-3h/src/control/mb3.rs) divides level RPM
by four to obtain whole fan-clock Hz. Level 0 supplies Sleep, levels 1, 3
and 4 supply the three Manual settings, and all six drive stepped Auto.
The 3H wire order `10:1…10:6` reverses the EEPROM level order. Favorite
uses `10:7`. A stored 390 RPM therefore gives a 97 Hz command. See
[AutoCurve and stepped control](AUTO_CURVE.md).

## 3. 3H aliases

| Alias | Address | Slot | Overlaps |
| --- | --- | --- | --- |
| `DATA_RESET` | `0x02A0` | `0x75` | Bytes 0–3 of `COLA0` |
| `SUBMODE` | `0x02A4` | `0x76` | Bytes 4–7 of `COLA0` |
| Parked slots | `0x1FE0` | 56 IDs | `BEEP_STATE` |

`Record` owns each byte once, through `COLA0` and `BEEP_STATE`. The alias
fields remain accessible through `Image::get` and `Image::set`. The
application maps MIIO `15:4` to the two 16-byte COLA ranges, so changing
that string can change the overlapping bytes. It never writes the aliases
as separate settings. Their independent meaning in v17 remains uncertain.

## 4. Other 3H regions

`UNKNOWN_REGIONS` lists ranges outside the typed record. Their widths are
conservative estimates. The live application separately identifies two
words in this catalogue, at `0x0240` and `0x02E0`.

| Address | Len | Slots | What is known |
|---|---|---|---|
| `0x0044` | 4 | `0x01` | Unknown |
| `0x0054` | 4 | `0x1E` | – |
| `0x0060` | 384 | `0x21…0x2C` | Twelve 32-byte pages, one slot each. Internal structure unknown. |
| `0x01EC` | 4 | `0x44` | Unknown |
| `0x0220` | 28 | `0x4C…0x52` | Unknown |
| `0x0240` | 4 | `0x57` | Read-only hardware version in the application cell map |
| `0x0260` | 24 | `0x5D…0x62` | Defaults 81000 and 28800 (`0x08017854`, `0x08017888`) correspond to 22:30 and 08:00 if interpreted as seconds of day. Schedule semantics remain unconfirmed. |
| `0x0280` | 24 | `0x63…0x68` | Unknown |
| `0x02E0` | 32 | `0x77` | First four bytes used for display unit by the application, remainder reserved |

## 5. 3H reference boot behaviour

The stock initializer at `0x08016E8C` reads 16 bytes at `0x0020` and compares
the first 15 with the model text. On a failed read or a mismatch it writes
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
[wear counter](FILTER_LIFE.md) with the last readable filter. The
[RFID reader](DRIVER_RFID.md) handles tag pages separately.

## 7. 3H application writes

The [live cell map](../mcu/crates/eeprom-3h/src/settings.rs) contains 34
aligned words including the two UID words. The hardware version at `0x0240`
is read-only. The first word at `0x02E0` holds the display unit. The
3H MIIO setter `15:12` accepts 0 or 1 and changes this field only when
the country value is 1.

The [3H writer](../mcu/apps/app-3h/src/nv.rs) saves changed settings, speed
values, filter statistics and other mapped values as individual verified
words. A panel factory reset uses the same path for changed settings.
The separate [`Image::diff` API](../mcu/crates/eeprom-3h/src/diff.rs) can
compare full images and produce one span per changed page. The live writer
does not flush complete images.

## Simulator layouts

The [layout codec](../mcu/crates/product-inputs/src/nv.rs) defines offsets
and widths. [`Stored`](../mcu/crates/product-inputs/src/nv/settings.rs)
decodes recognised fields independently and encodes changes relative to
the preceding settings. [Application storage](../mcu/apps/app-purifier/src/storage.rs)
handles marker checks, display units, gas checkpoints and verified writes.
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
| `0x01E0` | 1 | Power |
| `0x02A4` | 1 | Brightness, 0 bright through 2 off |
| `0x02E0…0x02F7` | 24 | Six little-endian gas estimator words |

The gas record occupies one page in slot order `0x3A…0x3E`, then `0x38`.
The application checkpoints it on a power-off transition after a valid
[gas sample](DRIVER_TH.md#smartmi-gas-compensation). Child lock and display
unit are volatile. The adjacent handoff bytes at `0x0047` and `0x0060`
remain untouched.

## Verification

[Layout tests](../mcu/crates/product-inputs/tests/nv.rs) and
[settings tests](../mcu/crates/product-inputs/tests/settings.rs) use synthetic
images to check exact byte changes and preservation of adjacent fields.
The [3H capture tests](../mcu/crates/eeprom-3h/tests/captured_image.rs)
optionally compare a local stock image. From `mcu/`, run
`cargo test -p eeprom-3h --test captured_image -- --nocapture` to see
whether a capture was found. Lookup checks `AP3H_EEPROM_IMAGE`, then
`AP3H_EVIDENCE_DIR`, then `.evidence/` up to the repository root.
A missing optional capture prints `SKIP`. An explicitly configured missing
path fails. Captures are excluded from the repository.
