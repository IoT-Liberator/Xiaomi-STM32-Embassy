# Stock-compatible slot images

The stock bootloader's slot header and hand-off are described in
[STOCK_BOOTLOADER.md](STOCK_BOOTLOADER.md) sections 2, 4.2, 4.3 and 8.

| Offset | Contents |
|---|---|
| 0x000 | CRC, little-endian u32 |
| 0x004 | Total length from slot base, little-endian u32 |
| 0x008–0x1ff | Reserved, filled with 0xff by the packer; in a signed image 0x008–0x087 hold the signature block ([../MCU_UPDATE.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md), "Who made the image") and the rest stays 0xff |
| 0x200 | Application vector table and loadable image |

The primary slot starts at `0x0800c000` and holds at most `0x34000` bytes.
The CRC covers bytes from offset 8 through the end of the image. It uses the
reflected polynomial `0xedb88320`, initial value zero and no final XOR. A zero
CRC disables the stock integrity check, so this package rejects it.

Before sending an image, `slot_image::verify` requires a length of at least
`0x1001` (the staging copy threshold) and enough space for the first two
vectors, at most the primary slot size, and equal to the header length. It
requires a nonzero matching CRC, a four-byte-aligned initial stack pointer in
`0x20000000 < SP <= 0x20040000`, and an odd Thumb reset vector whose address
lies in the image after those two vectors. These checks prevent unsafe lengths,
unchecked data and invalid hand-off targets (sections 2, 4.2 and 8).

From `mcu`, run `cargo xtask pack` to build a release application and write
`target/pack/app-3h.slot.bin`. Use `--elf PATH` to pack an existing ELF and
`--out PATH` to select the output. Load segments use physical addresses; gaps
are filled with `0xff`. The length is padded to at least `0x1001` bytes, then rounded up to a
multiple of four; the shortest output is therefore `0x1004` bytes. The packer verifies the bytes read back from disk.

Run host checks with `cargo test -p slot-image -p xtask -p board-3h` from
`mcu`. Run emulator tests with `python3 -m pytest -q -rs` from
`sim/stock-bootloader`; its README explains the private evidence bundle.

## Evidence

Run on 2026-11-13 in the development container, hardware release build (`0xc448` bytes):

- `tests/test_packed_image.py` against the unmodified stock bootloader in the emulator (private bundle; these three
  tests skip without it): with our image in the primary slot the bootloader hands off to exactly our reset vector with
  `VTOR = 0x0800c200` and no flash erase or write; with our image in staging and a different valid image in the primary
  slot it erases the primary sectors, programs exactly our image and then enters it; continuing into our own reset code,
  the stack pointer equals our vector table's initial value within 16 instructions and before any RAM write.
- The stack pointer is loaded by `__pre_init` (`app-3h/src/startup.rs`); the same third test failed on a build that
  did not load it (checked once by hand, then with the `set-sp` feature of `cortex-m-rt`), so it does test the claim.
  The bootloader does not load the stack pointer at hand-off (STOCK_BOOTLOADER.md §4.3).
- The vector table at the head of the image is the start-up-only table; the run-time table follows at `0x0800C400`
  (HANDOFF.md).
- Without the bundle, the Python harness recomputes the CRC with its own implementation and checks length and vectors.

Limits: the emulator is not the device (STOCK_BOOTLOADER.md §9). The image only gets as far as its first instructions
in the emulator; on the 3H's STM32 the stock bootloader installs and starts it (2026-12-11, over XMODEM from both the
stock ESP32 firmware and this one). The startup cleanup and its limits are described in [HANDOFF.md](HANDOFF.md).

## Review record

Orchestrator review plus one independent Codex review (static; it could not run the emulator on its host). Its three
findings were applied: the packer rejects a reset vector that points into a gap or into padding rather than into bytes
of a load segment; the minimum length is applied before rounding, so a short image is `0x1004` bytes, not `0x1001`; the
staging test asserts that the two images differ and that the primary erase and program events happened.

## Not in this package

- Update entry and its flag protocol.
- Boot-attempt stage (decision D3).
- Start-up clean-up is covered separately in [HANDOFF.md](HANDOFF.md).
- Sender-side validation on the other processor.
- Signatures.
