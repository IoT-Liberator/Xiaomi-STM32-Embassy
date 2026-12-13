# EEPROM layout of the Air Purifier 3H as used by stock firmware v17

Status: **WP-0.6 deliverable, 2026-11-12.** Derived from static analysis and emulation of the v17 image and from one captured
8 KiB image in the owner's private bundle. No hardware was touched. The typed model is the crate
[`mcu/crates/eeprom-3h`](../../mcu/crates/eeprom-3h); this document explains it and records what is still open.
Captured values are device-specific and are deliberately absent from this repository: only addresses, widths, ranges and
firmware-wide constants appear here. Addresses of the form `0x0801xxxx` are v17 code addresses.

**Hard stop (SITE_PLAN §3) still applies: nothing writes the real EEPROM until WP-0.5 is done and the owner holds a backup.**
The crate does no I/O.

## 1. Device and addressing

- FT24C64A, 8192 bytes, 32-byte write pages, on I2C1 (PB6/PB7, 100 kHz), 7-bit address 0x50. The bus is shared with the T/RH
  sensor and the RFID reader ([PINMAP](PINMAP_AC-M6-B01.md) §4.3).
- v17 reads with `0x080235F4` and writes with `0x080236C2`; both take a page number and an offset inside the page, so the device
  address is `page * 32 + offset`.
- Setters never write directly. They queue a **slot id**; the writer task (`0x080166FA`) looks the id up in a table of
  `(page, offset)` byte pairs in RAM at `0x20000078` (lookup at `0x08016752`) and performs the write.
- The table has 0x78 entries (ids `0x00…0x77`). The length is inferred from the next object in the data section; the firmware does
  not bounds-check the id. We recovered the table by running v17's start-up code in an emulator and reading the initialised RAM; it
  agrees with the owner's earlier, independent extraction. The crate's `location()` reproduces it and a test compares all 256 ids
  against a second transcription.
- No whole-device checksum or CRC was identified. The integrity checks we did find are the model marker and per-field range checks
  at boot (§5); others may exist.
- Many ids (57 of 120) map to the pair `(0xFF, 0)`, address `0x1FE0`. This is a real location, not a sentinel: slot `0x1D` (beep
  state) is read from it at boot and written by its setter. The other ids that share it are "parked"; if v17 ever writes one of
  them it overwrites the beep state. `Slot::is_parked()` reports them.

## 2. Understood fields (owned by `Record`)

All numeric fields are little-endian `u32`. "Conf." follows the crate's `Confidence`: **H** address and role proven by the
setter → queue → table path; **M** address proven, meaning/unit rests on context.

| Address | Len | Slot | Field (`fields::…`) | Type | Conf. | v17 evidence | Range v17 enforces |
|---|---|---|---|---|---|---|---|
| `0x0020` | 16 | – | `MARKER` | `Marker` | H | init `0x08016E8C` reads 16 bytes (`0x08016F3A`), compares 15 with the model text | must equal `smartmi_air_ma4` + NUL |
| `0x0040` | 4 | `0x00` | `MODE` | `Mode` | M | setter `0x08018334` | value meanings not established |
| `0x0048` | 4 | `0x0C` | `USE_TIME` | `UseTime` | M | setter `0x08018FE4`; task `0x0800F274` adds 300 per 300 running passes (`0x0800F344`); written by our firmware the same way | unit likely seconds, unproven |
| `0x004C` | 4 | `0x0D` | `APP_EXTRA` | `AppExtra` | M | setter `0x08018F64` | – |
| `0x0050` | 4 | `0x1C` | `LED_LEVEL` | `LedLevel` | H | setter `0x08018998` | 0…2 |
| `0x0058` | 4 | `0x74` | `I2C_RECOVERIES` | `I2cRecoveries` | H | incremented at `0x08021368`/`0x08021408` after more than four consecutive bus errors; saved through `0x08018050` | – |
| `0x01E0` | 4 | `0x3F` | `RUN_STATE` | `RunState` | H | getter `0x080184EA`; 1 = the periodic task accumulates use time, volume, AQI samples | – |
| `0x01E4` | 4 | `0x41` | `STORED_VERSION` | `StoredVersion` | H | init compares with the firmware's own version (17) and rewrites | – |
| `0x01E8` | 4 | `0x43` | `CHILD_LOCK` | `ChildLock` | H | setter `0x08019070` | 0…1 |
| `0x01F0` | 4 | `0x53` | `COUNTRY` | `Country` | M | setter `0x08019128` | code mapping unknown |
| `0x01F4` | 4 | `0x71` | `AQI_THRESHOLD_GOOD_H` | `AqiThreshold` | H | setter `0x080180CC` | validated against other thresholds (not modelled); init default 75 |
| `0x01F8` | 4 | `0x73` | `LED_STATE` | `LedState` | M | setter `0x08018A40` | – |
| `0x0200…0x0214` | 6 × 4 | `0x45…0x4A` | `LEVEL_SPEED[0…5]` | `Speed` | H | setter `0x08018514` | unit unproven (see below) |
| `0x0218` | 4 | `0x4B` | `FAVORITE_SPEED` | `Speed` | H | setter `0x08018890` | – |
| `0x0244` | 4 | `0x59` | `FILTER_USE` | `FilterUse` | H | weighted seconds; setter `0x08018C50`: aggregate `a + 3b/2 + 2c`; divided by 3600 at `0x08018CC4`; written by our firmware every 300 running passes, on a new tag and at a reset | – |
| `0x0248` | 4 | `0x5A` | `PURIFY_VOLUME` | `PurifyVolume` | M | setter `0x08018D44` | unit unknown |
| `0x024C` | 4 | `0x5B` | `AQI_SUM` | `AqiSum` | H | `0x08018DA8` | – |
| `0x0250` | 4 | `0x5C` | `AQI_SAMPLES` | `AqiSamples` | H | `0x08018DA8` | – |
| `0x0298` | 4 | `0x69` | `FILTER_MAX_TIME` | `FilterMaxTime` | H | hours; used by `0x08018CC4` (remaining life) | 2000…6000; default 3500 |
| `0x02A0` | 16 | `0x54` | `COLA0` | `Opaque16` | M | `0x08019354` ("Cola0") | opaque, may identify the device |
| `0x02C0` | 16 | `0x55` | `COLA1` | `Opaque16` | M | `0x080193D8` ("Cola1") | opaque |
| `0x1FE0` | 4 | `0x1D` | `BEEP_STATE` | `BeepState` | H | setter `0x08018AE8`; read at boot | shared with all parked slots |

Speed fields: the pin-map work shows that v17 commands the fan with a clock whose **frequency** is the commanded value (0…3200,
[PINMAP](PINMAP_AC-M6-B01.md) §5). The stored speed values are therefore plausibly that frequency in hertz. This is an inference;
the path from these fields to `MOTOR_Set` was not traced.

## 3. Aliases

| Alias field | Address | Slot | Overlaps | Handling |
|---|---|---|---|---|
| `DATA_RESET` | `0x02A0` | `0x75` | bytes 0…3 of `COLA0` | not in `Record`; reachable with `Image::get/set` |
| `SUBMODE` | `0x02A4` | `0x76` | bytes 4…7 of `COLA0` | same |
| every parked slot | `0x1FE0` | 56 further ids | `BEEP_STATE` | not modelled individually |

The v17 table really contains these collisions. `Record` owns each byte once (through `COLA0` and `BEEP_STATE`), so
`write(read())` is the identity and no value is written twice with different content. Which interpretation of `0x02A0…0x02A7` is
live on a real device (string half or the two words) is open; our firmware must not write either until that is settled.

## 4. Mapped but not understood (`UNKNOWN_REGIONS`)

Preserved byte for byte; the crate offers no typed access. Single-slot entries are assumed to be 4 bytes wide, because every slot
whose width is proven is a 4-byte word (the two strings aside).

| Address | Len | Slots | What is known |
|---|---|---|---|
| `0x0044` | 4 | `0x01` | nothing |
| `0x0054` | 4 | `0x1E` | – |
| `0x0060` | 384 | `0x21…0x2C` | twelve 32-byte pages, one slot each; structure not established |
| `0x01EC` | 4 | `0x44` | nothing |
| `0x0220` | 28 | `0x4C…0x52` | nothing |
| `0x0240` | 4 | `0x57` | nothing |
| `0x0260` | 24 | `0x5D…0x62` | range-checked at boot. Init defaults 81000 and 28800 appear in the code (`0x08017854`, `0x08017888`), which would be 22:30 and 08:00 as seconds of day: probably the sleep/wake schedule, unconfirmed |
| `0x0280` | 24 | `0x63…0x68` | nothing |
| `0x02E0` | 32 | `0x77` | width unknown, whole page reserved |

The test `every_programmed_byte_is_accounted_for` fails if a captured image has a programmed (non-`0xFF`) byte outside the
tables of §2–§4, so a device whose firmware used further locations will be noticed. It passes for the one image examined.

## 5. What v17 does at boot (`0x08016E8C`)

Established:

1. Creates its queue and mutex, then reads the 16-byte marker at `0x0020` (`0x08016F3A`) and compares 15 bytes with the model text.
2. If the read fails or the marker differs, it writes the marker (`0x08016F50`, `0x08016F74`) and treats the device as
   uninitialised: the fields below receive firmware defaults.
3. It then walks a fixed sequence of about 28 four-byte fields. For each: read through the slot table; on a failed read, an
   uninitialised device or an out-of-range value, write a default (the routine contains 30 reads and 48 writes in total). Defaults
   and bounds seen in the code include 75 (`0x08017236`; matches the AQI threshold), 2000 as a lower bound and 3500 as the replacement value (`0x08017612`, `0x08017626`; matches the filter life), 81000 and
   28800 (§4).
4. The stored version (`0x01E4`) is compared with the firmware's version (17) and rewritten when different; per the owner's
   analysis the speed fields are rewritten in that case (SITE_PLAN §3, risk table).
5. A write failure is logged with the element index.

Not established in this WP (open): the exact field order of step 3, the complete list of defaults (including the speed table),
exactly which fields the version migration rewrites and with what, and whether the boot path ever writes a parked slot.

## 6. RFID-related data

No EEPROM field was found that belongs to the filter RFID path. The RFID module reads the tag over I2C1 on demand; filter life is
kept as `FILTER_USE` / `FILTER_MAX_TIME`, and no tag UID or key is persisted in any understood field. The twelve unknown pages
(`0x0060…0x01DF`) have not been tied to any module and are the only sizeable candidate; this stays **open** until their writer is
found. Keys, if any are recovered later, must never be committed.

## 7. Rules for our firmware

- Treat the device as `Image`: read all 8192 bytes, change fields through the typed API, write back with `Image::diff` (at most one write per
  page that differs, spanning its first to last changed byte, never crossing a page; unchanged pages are not written). Never erase or rewrite regions we do not own.
- Keep the marker. Without it v17 re-initialises the device after a downgrade.
- Our firmware writes the fields v17's setters write (MIIO_PARITY.md, DRIVER_EEPROM.md): settings, speeds, filter, AQI threshold, country, temperature unit and statistics, each as one 4-byte page write read back, and only when the value changes.
- Write only values the v17 setter would accept (`try_new`); out-of-range values make v17 restore defaults at its next boot.
- Do not write the alias fields, parked slots or unknown regions. One exception, our own: the UID of the current filter at
  `0x0400` (UID bytes 0–3) and `0x0404` (bytes 4–6, then `0x5A`). v17's table ends at `0x02DF` (plus the reserved page
  `0x1FE0`), and `0x0300…0x1FDF` reads erased in the bench unit's dump; v17 never reads these words.
- Stored version: the owner decides (new decision, proposed as D5).
  - **A. Leave at 17.** v17's version migration does not trigger after a downgrade; its marker and range checks (§5) still run. Our own schema version must then live elsewhere
    (e.g. on the ESP32). Recommended.
  - **B. Write our own number.** A downgrade triggers v17's migration, which rewrites the speed fields; and we need an unused
    location for anything extra, which does not exist with certainty.
- Back the EEPROM up before installing (over SWD). Since 2026-12-05 the firmware no longer
  waits for the host's confirmation before writing (owner decision).

## 8. Tests and how to run them

`cargo xtask test` (from `mcu/`) runs unit and property tests on synthetic data everywhere. The captured-image tests
(`tests/captured_image.rs`) look for the image via `AP3H_EEPROM_IMAGE` (file), then `AP3H_EVIDENCE_DIR` (bundle root), then a
`.evidence/` directory above the crate. Without any of these they print `SKIP: private evidence bundle not found …` and pass; a
variable that points at a missing file fails. They assert layout facts only and report failures as offsets, never as content.

## 9. Review record

Schema design, crate and document: orchestrator; the slot table was first transcribed by a Codex worker and is checked by
a test against a second transcription. Independent code review by a second model family (Codex worker, 2026-11-12) raised two
blockers and seven further findings; fixed: bundle lookup bounded to the repository root, capture-specific observations removed
from this document, codecs made panic-free for any slice length, device-value range assertions removed from the captured-image
tests, per-field round-trip on the capture including aliases, catalogue-completeness test compares names. Not adopted: redacting
`Debug` of numeric fields and `Record` (only the opaque strings are redacted; callers must not log records in release builds).

## 10. Open questions

1. Order, defaults and migration details of the boot routine (§5) — needed before our firmware writes anything, and to predict a
   downgrade exactly. Best done by emulating `0x08016E8C` against a synthetic image.
2. `0x02A0…0x02A7`: string half or two words (§3).
3. Meaning of the unknown regions, first the twelve pages and the `0x0260` block.
4. Units of `USE_TIME`, purified volume and the speed fields. `FILTER_USE` is weighted seconds and `FILTER_MAX_TIME` is hours (`0x08018CC4`).
5. Only one device image has been examined; a second capture would show which fields are per-device calibration.
