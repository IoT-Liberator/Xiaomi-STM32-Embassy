# Filter RFID reader

The [five OLED profiles](../../apps/purifier/README.md) share a CLRC663-compatible reader
driver at I²C address `0x28` on the [EEPROM bus](eeprom.md).
All five use page 8 for [wear accounting](../../apps/purifier/filter-life.md). The 3H
also keeps a copy in EEPROM. On the other four a readable tag supplies
the initial use count. The [3C and 4 Lite counters](../../apps/purifier/filter-life.md#3c-and-4-lite)
use EEPROM without an RFID reader.

| Profile | Bus | Reader reset | Application behaviour |
| --- | --- | --- | --- |
| [3H](../../boards/purifier/ac-m6-b01.md) | I2C1 PB6/PB7 | PB8 | Read tag identity, product fields and use. Write and verify page 8. |
| [Elite](../../boards/purifier/meb1-board.md) | I2C1 PB8/PB9 | PC12 | Read identity, product fields and use. Update page 8 on the CLRC663 path only. |
| [4](../../boards/purifier/mb5-board.md) | I2C1 PB6/PB7 | PB8 | Read tag identity and product fields. Read and write the filter's use. |
| [4 Pro](../../boards/purifier/ac-m15-sc-b01.md) | I2C2 PB10/PB11 | PB2 | Same as 4. |
| [Smartmi](../../boards/purifier/za1-board.md) | I2C1 PB6/PB7 | PB8 | Read identity, product fields and use. Update page 8. |

## Reader protocol

The [CLRC663 driver](../../../mcu/crates/drivers/clrc663/src/chip.rs) writes a
register number, issues STOP and then reads one byte in a separate transfer.
This matches 3H v17. A combined write/read returned incorrect
values on the observed 3H reader. Its Version register (`0x7F`) returned
`0x18` and it acknowledged only with PB8 low.

`Clrc663::start` resets the chip, loads its ISO/IEC 14443 Type A protocol
at 106 kbit/s, disables hardware CRC and enables the RF field. Exchanges
flush the FIFO, clear interrupt flags and poll IRQ0 up to 60 times with a
500 µs delay between unsuccessful polls. Bus transfer time is additional.
The driver handles CRC_A in software. Selection uses REQA and anticollision
through the cascade levels, checking the block check character and SAK CRC.
The application expects a seven-byte UID and a final SAK of zero.

A 3H bench filter matched an NTAG213 with ATQA `00 44` and capability
container `E1 10 12 00`. Its four-bit write acknowledgement can raise
`MinFrameErr` on the reader. The driver checks the nibble left in the FIFO.
The [shared scan service](../../../mcu/crates/purifier-sensors/src/rfid.rs) also reads
the page back before confirming a write.

## 3H tag contents and schedule

The [shared reader task](../../../mcu/apps/purifier/src/storage/tag_task.rs) holds reset high for
10 ms, drives it low and waits 20 ms. It scans at boot, after the filter
door closes and on request from the filter account, normally every 300 running
seconds. It asks the reader to turn the field off after each scan.

| Tag data | Use on 3H |
| --- | --- |
| UID | Associates the filter with the EEPROM wear counter. |
| Pages 4–7 | Sixteen bytes of product information. The 3H wire mapping exposes the UID and product fields at `14:1…14:5`. |
| Page 8 | Little-endian `u32` of weighted seconds. This is the only page written. |

The filter's protected fields require successful tag authentication. A
selected tag can supply a UID even when these fields are unavailable.
The [reader task](../../../mcu/apps/purifier/src/storage/tag_task.rs) supplies
`observation(app)` to the [control task](../../../mcu/apps/purifier/src/runtime/control.rs).
A partial read can expose the UID and available product data. A use write
also requires a valid page 8 for the UID held by the account. Opening the
door invalidates the selection and pending scan, even if the contact closes
before the next host message.

After reading the use page, the reader checks the scan generation, the
interrupt's pending opening and the supervisor's contact mailbox before
handing a page update to the driver. This covers an opening before the
next supervisor tick as well as a brief opening sampled while control
was sending a radio reply. Both observers still receive the event. A
transfer already submitted to the reader can finish after the cover opens.
The next closed interval requires a fresh selection and use reading.

The MCU passes product codes to the host without assigning filter names.
Code `11` was observed on a grey filter. Other colour and product mappings
are unconfirmed.

Stock 3H v17 remembers the previous UID only in RAM.
The Rust application also keeps a UID in [two EEPROM words](../../apps/purifier/eeprom-layout.md#6-3h-filter-identity).
The [reconciliation rule](../../apps/purifier/filter-life.md#3h-tag-reconciliation) prevents a
lagging counter on the same filter from reducing the recorded use.
A page update requires a matching UID and a successful page read.
[Automatic synchronization](../../apps/purifier/filter-life.md#synchronizing-the-same-tag)
can only advance usage. An explicit reset or hours command may lower it.
If confirmation is lost, the previous page value is no longer evidence of
current use. The next scan reads the page without retrying the write. The 3H
bench observed page 8 advance from 40 to 60 to 80 weighted seconds with
a shortened interval and retain 80 after restart.

## Start of the reader

On all five boards the first RFID bus probe waits for the initial settings
read to finish, including when that read fails. On 3H the reset pulse can
overlap the EEPROM read. The [reader task](../../../mcu/apps/purifier/src/storage/tag_task.rs)
owns the reset line and shares the I²C bus with the settings writer. A CLRC663 probe
asserts reset high, releases it low and checks register `0x7F` for `0x18`
or `0x1A`. The FIFO register is `0x05`. Elite first probes the opposite
reset polarity. A value of `0xA1` at `0x37` identifies an alternate layout
with FIFO `0x09`. That path leaves the reader in reset and reports no tag.
No driver for this alternate layout is active.

The [chip driver](../../../mcu/crates/drivers/clrc663/src/chip.rs) limits each
poll for a response. The [scan](../../../mcu/crates/purifier-sensors/src/rfid.rs)
turns the field off on success and on error. A version match alone cannot
establish that a filter is present.

### Elite, 4, 4 Pro and Smartmi

The application accepts a tag after authentication and a successful page 8 read. Tag availability affects
filter diagnostics and wear accounting only. Motor speed is independent of it. The
[tag rules](../../../mcu/apps/purifier/src/filter/tag.rs) are the same on the four boards:

- The reader scans at startup and after a door or lid closes. During
  discovery, ten failures 100 ms apart mark an unknown filter as missing.
  Filter life is then unavailable. The 4 and 4 Pro also report fault 4 on
  `2:2`. Discovery continues every five seconds.
- Losing the reader during a periodic scan preserves the last known
  account. The next successful scan must verify the wear counter before
  the radio may adjust or reset it. Until then the SET domain and write
  both return `-4004` on these four boards.
- Page 8 holds use in weighted seconds. It seeds the account after a cold
  start or a change of UID. A door opening revokes write permission and
  retains the last UID and count for comparison on the next selection.
- The reader fetches pages 4 to 7 in a separate exchange. If that read
  fails it asks again at the next scan. The [wire mapping](../../protocols/miio/properties.md#additional-product-properties)
  exposes tag fields on service 12 for Elite, 4 and 4 Pro and on service 14 for Smartmi.
- Every 300 seconds of applied drive the reader compares page 8 with the
  account. It writes only when the page is behind and verifies the result.
- The reader retries a failed startup probe after a reset pulse. After
  each unsuccessful pair of probes it waits up to five seconds for another
  request. A bus error during tag selection, before a page write, triggers
  one reset and immediate retry. If a write loses confirmation, the next
  scan reads the page first. A missing report preserves the established account.

One 4 Pro filter was read and written with this firmware. The original firmware
then read the same use from it. Keep a copy of pages 4 to 8 before the first
write on other hardware.

## Verification

[Reader tests](../../../mcu/crates/drivers/clrc663/tests/reader.rs) exercise
register traffic and frame handling. [Scan tests](../../../mcu/crates/purifier-sensors/tests/rfid.rs)
cover UID matching and write verification. [Product tests](../../../mcu/crates/product-inputs/tests/profiles.rs)
cover reader selection. The [transfer scenarios](../../../sim/cortexsim/tests/filter/filter_tag.rs)
cover wear while running, a stopped unit, a failed scan and a different
UID during selection. No simulator result establishes electrical
compatibility with the reader fitted to a particular unit.
