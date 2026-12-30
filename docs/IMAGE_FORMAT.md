# Image formats and boot addresses

A transfer file has a board-specific envelope. The first two words of the vector table are the initial stack pointer
and the Thumb reset entry.
The address used to start the application and the offset of its first
vector within the file are separate quantities.

| Selector | First vector in file | First vector in MCU flash | Transfer format |
| --- | ---: | --- | --- |
| [mb3](PINMAP_MB3.md) | 512 | `0x0800C200` | 3H slot with 512-byte header |
| [meb1](PINMAP_MEB1.md) | 8 | `0x08008000` | Two header words, application and trailing CRC |
| [mb5](PINMAP_MB5.md) | 0 | `0x08008000` | 227,330 bytes, padded payload and six check bytes |
| [vb4](PINMAP_VB4.md) | 0 | `0x08008000` | Same envelope as 4, different linked peripherals |
| [za1](PINMAP_ZA1.md) | 0 | `0x08002000` | 236,695 bytes, padded payload and six check bytes |
| [mb4](PINMAP_MB4.md) | 0 | `0x08002000` | 56,322 bytes, padded payload and six check bytes |
| [mb4a](PINMAP_MB4A.md) | 0 | `0x08002000` | Same envelope as mb4, different keys and serial identity |
| [rmb1](PINMAP_RMB1.md) | 0 | `0x08002000` | Same envelope as mb4, different timer and UART wiring |

**The 3H update flag at `0x08008000` overlaps the first vector of Elite,
4 and 4 Pro.** Only the OLED boards implement [update entry](UPDATE_ENTRY.md).
Both 3C profiles and 4 Lite refuse updates. Transfer lengths describe observed
files. They do not establish usable hardware flash boundaries.

The [packer](../mcu/xtask/src/product.rs) checks the selected product
against the `PURIFIER_MODEL` symbol in the ELF before extracting the 4
or 4 Pro payload. A standalone `cargo xtask verify` checks the format
of the resulting file. It accepts both 4 and 4 Pro files with either selector because
[their envelopes do not identify the model](UPDATE_ENTRY.md).
Keep the target identity with the file throughout distribution.

## Transfers with an outer CRC

[The transfer codec](../mcu/crates/purifier-models/src/lib.rs) reads the
following layouts. CRC fields are little-endian. The outer CRC covers all
preceding bytes, including any inner checksums.

- **Elite** stores the CRC of the application in the first word and
  the application length in the second. The length excludes the eight
  header bytes and trailing CRC. The simulator allows up to `0x38000`
  application bytes.
- **4 and 4 Pro** fill the 227,324-byte payload with `0xff` after the
  program. An 8-bit wrapping sum and a bytewise XOR cover the entire
  padded payload. A four-byte CRC follows them.
- **Smartmi** uses the same checksum sequence over 236,689 bytes, with
  its own vector base and RAM layout.
- **3C and 4 Lite** use the same checksum sequence over 56,316 bytes.
  The program ends before `0x0800FBFC`. The six check bytes belong to the
  transfer. Neither the loader nor any trailing flash contents are supplied.
  The three formats are indistinguishable by checksum. The [collector](../mcu/xtask/src/artifacts.rs)
  builds each file from its own ELF and records its selector and address range.

From `mcu/` run `cargo xtask pack --board mb5` and then
`cargo xtask verify --board mb5 target/pack/mb5.bin`. The
[ELF inspector](../mcu/xtask/src/product.rs) checks the selected
`PURIFIER_MODEL` symbol, vector layout, reset entry, segment placement
and memory limits. A valid 4 family envelope alone cannot identify the pinout.
The three GD32 applications also include the selector in the [loader marker](UPDATE_ENTRY.md#4-4-pro-and-smartmi).
`verify` checks the format without enforcing this marker. [The simulation](../sim/cortexsim/README.md)
boots the verified payload directly, bypassing any vendor loader.

## Signed files

An updater on the host takes files of this project only [signed](INSTALL_AND_RELEASE.md#2-sign). An original
file retained for restoration lacks this signature. The five OLED models have the
same header of 512 bytes. On the 3H it is the slot header, which has room for the signature. The other
four get it in front of the whole transfer file, and the updater takes it off again before it
sends the file. All numbers are little-endian unless noted.

| Offset | Bytes | Contents |
| --- | ---: | --- |
| `0x00` | 4 | CRC of everything from `0x08` to the end, as in the [slot header](#3h-primary-slot) |
| `0x04` | 4 | Length of the signed file |
| `0x08` | 4 | `MSIG` |
| `0x0C` | 2 | Format, 1 |
| `0x0E` | 1 | Kind: 1 3H, 2 Elite, 3 the 4, 4 the 4 Pro, 5 Smartmi |
| `0x0F` | 1 | Algorithm, 1: ECDSA P-256 with SHA-256 |
| `0x10` | 6 | Major, minor and patch version, two bytes each |
| `0x16` | 2 | 0 |
| `0x18` | 4 | Build: the first eight hexadecimal digits of the commit |
| `0x1C` | 4 | Length of the signed file again |
| `0x20` | 8 | First eight bytes of the SHA-256 of the public key's point |
| `0x28` | 32 | SHA-256 of everything from `0x200` on |
| `0x48` | 64 | Signature over the 64 bytes from `0x08`: r, then s, big-endian |
| `0x88` | 376 | `0xFF` |
| `0x200` | | The program of the 3H, or the complete transfer file of the other models |

The kind keeps a file of the 4 away from a 4 Pro. The unsigned files cannot do that.
The ESP32 updater verifies the signature before sending the transfer. The 3H
loader retains all 512 header bytes in the slot, including the package metadata.
The running application reads the length and CRC for `91:4`. Its
[compiled version](../mcu/crates/link-service/src/firmware_version.rs) supplies
`91:5` on every profile.

The [release tool](../mcu/xtask/src/release.rs) turns a signed file back into the packer's output
and compares it with the [files that ran on a unit](UNITS.md). The scenarios of `cargo xtask sim`
take the unsigned file.

## 3H primary slot

The stock bootloader's slot header and hand-off are described in
[STOCK_BOOTLOADER.md](STOCK_BOOTLOADER.md) sections 2, 4.2, 4.3 and 8.

| Offset | Contents |
|---|---|
| 0x000 | CRC, little-endian u32 |
| 0x004 | Total length from slot base, little-endian u32 |
| 0x008–0x1ff | 0xff from the packer. In a signed file 0x008–0x087 hold the [signature](#signed-files) |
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

From `mcu`, run `cargo xtask pack --board mb3` to build the application and write
`target/pack/mb3.bin`. Default packing also writes identical bytes to
`target/pack/app-3h.slot.bin` for existing consumers. Use `--out PATH` to
select the output. The packer uses physical load addresses, fills gaps with
`0xff` and pads to at least `0x1001` bytes. Rounding up to a multiple of
four gives a minimum file of `0x1004` bytes. The packer reads back and
verifies the file.

Run host checks with `cargo test -p purifier-models -p slot-image -p xtask -p purifier-boards` from
`mcu`. The [loader tests](../sim/stock-bootloader/README.md) explain the private capture and the simulations that run without it.

### Startup and validation

The first table is used for [startup](HANDOFF.md). The runtime vector
table follows at `0x0800C400`. The loader calls the reset vector without
loading the stack pointer. The application's reset entry initializes the
stack before the normal Rust runtime starts.

[Packed-image tests](../sim/stock-bootloader/application/slot.rs)
check the CRC and header independently. With a local capture, the CortexSim loader suite checks handoff from the primary slot and installation of a different
valid image from staging. On a 3H unit, transfers from the stock and companion
ESP32 firmware have both installed and started the Rust application.
[Boot attempts](BOOT_ATTEMPT.md) and [update entry](UPDATE_ENTRY.md)
explain recovery and flag handling. Signing and sender validation belong
to the [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md).
