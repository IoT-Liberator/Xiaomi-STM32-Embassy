# Filter RFID reader and tag

The filter carries an NFC tag. v17 reads the filter use from it when a filter is fitted, and
writes its own count back to it while the same filter stays in. This page covers the reader
driver (`drv-clrc663`) and how `app-3h` uses the tag. Like v17, we write only page 8 (owner
decision, 2026-12-04).

## Hardware (bench, 2026-12-04)

| Item | Value | Evidence |
|---|---|---|
| Bus | I2C1 (PB6/PB7), shared with the EEPROM (0x50) and the T/RH sensor (0x44) | v17 accessors, bus scan |
| Address | 0x28 | v17 call sites, bus scan |
| Part | CLRC663 family: register 0x7F (Version) reads `0x18` | probe read; v17 FIFO accessor uses register 0x05 and its log names `IRQ1` |
| Reset line | PB8. The reader acknowledges only with PB8 **low**; v17 drives it high for 10 ms, then low | bus scan with PB8 high (no 0x28) and low (0x28 present) |
| Register access | write the register number, stop, then read one byte (two transfers, as v17) | v17 `0x0801B204`; a combined write-read returned wrong values |
| Tag | NTAG213: ATQA `00 44`, SAK `00`, 7-byte UID, capability container `E1 10 12 00` | probe read |

## Reader driver (`drv-clrc663`)

- `Clrc663::start`: soft reset, load the chip's own ISO/IEC 14443 A 106 kbit/s protocol set
  (command `LoadProtocol` with 0/0), CRC units off, RF field on.
- `transceive`: FIFO flush, interrupt flags cleared, data in, `Transceive`, poll IRQ0 for the
  receive or error flag (30 ms limit), then read the FIFO.
- `select`: REQA, then anticollision and select per cascade level (BCC and SAK CRC checked).
- `ntag::read` (READ, 16 bytes, CRC checked), `ntag::pwd_auth` (PWD_AUTH, PACK returned) and
  `ntag::write` (WRITE, one page, 4-bit ACK). A 4-bit answer is shorter than the chip's minimum
  frame: it raises the error flag with MinFrameErr (0x10) and leaves the bits in the FIFO, which
  is where the ACK is read, as v17 does (`0x0801B7C0`); a 4-bit NAK is reported as `Error::Frame`.
- CRC_A is computed in software. Host tests run the flows against a register-level fake,
  including "reading never sends a WRITE" and "WRITE needs the password and lands on its page".
- `xiaomi::password`: the v17 password from the UID, over a one-block SHA-1 checked against the
  FIPS 180 examples and, by property test, a reference implementation.

## Tag contents and v17 rule

Pages 0–3 (UID, lock bytes, capability container) read without authentication. Pages from 4 on
refuse a READ until PWD_AUTH. v17 derives the 32-bit password from the UID (`0x0801C054`):
four bytes of the UID's SHA-1, picked from an offset its first byte gives
(`drv_clrc663::xiaomi`). The scheme is publicly documented, and the owner decided on 2026-12-04 to
keep it in the repository.

v17 flow (`0x0800CE28`):

```mermaid
flowchart TD
    A[REQA, select, 7-byte UID] --> B{UID equal to the one kept in RAM?}
    B -- no --> C[PWD_AUTH, READ pages 4..8]
    C --> D[filter use = page 8; the other wear counters = 0]
    B -- yes --> E[PWD_AUTH, write a + 3b/2 + 2c to page 8]
```

The UID is kept in RAM only (no copy in the EEPROM image), so the first tag after a start is
always new and the use always comes from the tag. Page 8 is copied into the counter as stored,
so it is a little-endian `u32` of weighted seconds (the `FILTER_USE` unit, see
[FILTER_LIFE.md](FILTER_LIFE.md)). Pages 4–7 look like product data (on the bench tag, a gray filter: maker "JD", product "11", a BCD date 2024-04-08 and a serial); v17's use of them is not traced.

Product codes in page 5 as reported by web sources (owner, 2026-12-04); only "11" is confirmed on a
filter we have. The MCU passes the code through; naming it is the host's job.

| Code | Filter | Confirmed |
|---|---|---|
| "10" | Standard (blue) | no |
| "11" | True HEPA (gray) | yes, bench filter |
| "12" | Anti-formaldehyde S1 (green) | no |
| "13" | Antibacterial (purple) | no |

## In app-3h

`rfid.rs` runs inside the I2C1 task, one register access per bus lock. It reads the tag at
start, every 300 running seconds and, in addition to v17, after the filter door closes, with
the field off between reads. v17 checks the tag at start (`0x080114D2`) and after every 300
running passes (`0x0800F478` releases the semaphore the tag task waits on, `0x080110A0`), so a
stopped purifier does not read its tag. A read gives the UID and, after the password,
pages 4–7 and page 8. The UID and pages 4–7, uninterpreted, go to the host as
the stock 14:1–14:5 tag properties ([MIIO_PARITY.md](MIIO_PARITY.md)). `filter.rs` remembers the UID of the filter its use belongs to, in two words of our own at EEPROM
`0x0400` (outside v17's table; [EEPROM_LAYOUT.md](EEPROM_LAYOUT.md) §7). When the first tag since start has another UID, the tag's
use replaces the account's, like v17: a new filter starts from its own value. For the same UID, or when no UID is stored yet
(first start after v17, which keeps none), the tag counts only when it is not behind the EEPROM; a lower tag value keeps the
EEPROM and is overwritten by it (owner, 2026-12-05: on a stock-ESP32 unit a filter v17 showed at 56 % came back at 99 % from
its tag; v17 had evidently not been updating that tag). When the tag refuses the password or the read, only
the UID is known and the EEPROM value stays.

Write-back: every second `filter.rs` hands `rfid.rs` the account's use for the tag that seeded it.
When that same tag is read again (door closed, the 300 s check) and page 8 differs, the new value is
written to page 8 and read back. v17 does the same in `0x0800CE28`: an unchanged UID gets the
current aggregate written to page 8; a new UID has pages 4–8 read, the use taken from page 8 and
stored through the EEPROM setter at once (`0x0800D04A`); any reader or tag error ends the check with
no other effect (no fault, no message). A filter reset from the panel sets the use to zero and asks for a
read at once, so the zero goes to the tag without waiting for the period. A new tag is never written
before its own value has been read. Bench, 2026-12-04, with a 20 s period: 40 → 60 → 80 s written,
read back, and still 80 after a restart.

Bench result: tag `04 13 A1 52 74 19 90` (a new filter), page 8 = 0, so 100 %.

## Open

- The reset written to the tag is checked on the host only; on the bench it needs the panel gesture.
- The product codes of other filters. v17 formats the UID and pages 4–7 as text for its cloud
  properties and does nothing else with them.
- A missing or foreign tag: v17 shows and reports nothing, so neither do we (`Note::FilterUnknown`
  and `FaultCode::FilterTag` stay unused).
