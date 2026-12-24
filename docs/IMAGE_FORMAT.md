# Image formats and boot addresses

A transfer file has a board-specific envelope. The first vector in the
file is the initial stack pointer. The next is the Thumb reset entry.
The address used to start the application and the offset of its first
vector within the file are separate quantities.

| Selector | First vector in file | First vector in MCU flash | Transfer format |
| --- | ---: | --- | --- |
| [mb3](PINMAP_AC-M6-B01.md) | 512 | `0x0800C200` | 3H slot with 512-byte header |
| [meb1](PINMAP_MEB1.md) | 8 | `0x08008000` | Two header words, application and trailing CRC |
| [mb5](PINMAP_MB5.md) | 0 | `0x08008000` | 227,330 bytes, padded payload and six check bytes |
| [vb4](PINMAP_VB4.md) | 0 | `0x08008000` | Same envelope as 4, different linked peripherals |
| [za1](PINMAP_ZA1.md) | 0 | `0x08002000` | 236,695 bytes, padded payload and six check bytes |

**The 3H update flag at `0x08008000` overlaps the first vector of Elite,
4 and 4 Pro.** The four emulator targets have no installation procedure and,
apart from the 4 Pro's [optional hand-over](UPDATE_ENTRY.md#4-pro), no flash
writer or update entry. Transfer lengths describe observed
files. They do not establish usable hardware flash boundaries.

## Emulator transfers

[The transfer codec](../mcu/crates/slot-image/src/product.rs) reads the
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

From `mcu/` run `cargo xtask pack --board mb5` and then
`cargo xtask verify --board mb5 target/pack/mb5.sim.bin`. The
[ELF inspector](../mcu/xtask/src/product.rs) checks the selected
`PURIFIER_MODEL` symbol, vector layout, reset entry, segment placement
and memory limits. Once the ELF metadata is gone, a raw transfer alone
cannot identify which 4 family pinout it belongs to. [The simulation](../sim/cortexsim/README.md)
boots the verified payload directly, bypassing any vendor loader.

### Signed simulator transfers

The [host tool](../tools/product_transfer.py) binds one of `meb1`, `mb5`,
`vb4` or `za1` to an exact transfer. The binary keeps the layout above.
The signature covers a separate JSON manifest with the model, workspace
version, vector address and offset, key ID and SHA-256 digests of both the
complete file and the payload the simulator boots. The target is always `renode`,
a fixed name in the format that says simulator only. It dates from the first
simulator and stays, so that existing files remain valid.
Neither the Xiaomi updater nor the Matter companion can install these files
on the four physical controllers.

From the repository root, with Python 3.11 or newer, OpenSSL and the
[firmware toolchain](LOCAL_VALIDATION.md), pack a transfer for signing.
Set `KEY_ID` to the first 12 lowercase hex digits of SHA-256 over the
trusted P-256 public key's X and Y coordinates, each 32 bytes big-endian.

```sh
python3 tools/product_transfer.py pack mb5 out --key-id "$KEY_ID"
```

Sign the exact bytes of `out/mb5.sim.json` externally, including the final
line feed. Store the DER-encoded ECDSA P-256 signature over SHA-256 as
`out/mb5.sim.sig` beside `out/mb5.sim.bin` and the manifest. Use an
independently trusted PEM public key for verification.

```sh
python3 tools/product_transfer.py verify mb5 out --public-key "$PUBLIC_KEY" --simulate
```

Without `--simulate`, verification ends on the host. The short key ID
identifies the signer and OpenSSL verifies the signature with the supplied
full public key. With `--simulate`, the tool passes the verified bytes to
`cargo xtask sim --board mb5 --transfer PATH`. The simulation requires an
identical local firmware build for that model. It uses that build's ELF
for symbols and boots the received payload in the transfer test.

Use `SIMULATE_PRODUCTS=1 python3 tools/test_product_transfer.py -v` to run
all four suites with a temporary test key. The host tests also cover
fragmented input, corruption, truncation, changed manifests, a different
signer and swapping images between the 4 and 4 Pro.

### Matter OTA containers for the simulator

[The simulator packer](../tools/product_matter.py) uses the official CHIP
`src/app/ota_image_tool.py` to create and extract a Matter OTA file. Its
receiver runs on the host. The inner payload carries a controller transfer
and its existing signed manifest. **Keep these files off physical devices
and real OTA providers.** The ESP32 firmware has no receiver for this format.

The simulator uses CHIP's `TestVendor4` (`0xFFF4`) and local test product
IDs. They represent no physical products. The version number uses
`major × 1000000 + minor × 1000 + patch`, or `9001` for `0.9.1`.

| Board | Test product ID | Version string for 0.9.1 |
|---|---|---|
| Elite | `0xC101` | `0.9.1-renode-meb1` |
| 4 | `0xC102` | `0.9.1-renode-mb5` |
| 4 Pro | `0xC103` | `0.9.1-renode-vb4` |
| Smartmi | `0xC104` | `0.9.1-renode-za1` |

From the repository root, set `CHIP_OTA_TOOL` to the official Python tool
and `PUBLIC_KEY` to a trusted PEM public key. The `out/` directory should
contain a signed transfer as described above.

```sh
python3 tools/product_matter.py pack mb5 matter/mb5.renode-mcu.ota \
  --native out --public-key "$PUBLIC_KEY" --chip-tool "$CHIP_OTA_TOOL"
python3 tools/product_matter.py verify mb5 matter/mb5.renode-mcu.ota \
  --native out --public-key "$PUBLIC_KEY" --simulate
```

Verification works offline without CHIP. It checks the fixed header, the
exact test identity, the version, lengths and SHA-256 of the entire Matter
payload. The names `renode` and `RENODE-MCU` are part of the format, as above.
The inner data starts with `RENODE-MCU` followed by bytes `00 01`,
a little-endian 32-bit manifest length and a little-endian 16-bit signature
length. The remainder contains the exact JSON, DER signature and native
transfer, in that order. The ECDSA signature covers the manifest with the
controller model and transfer hashes. The outer Matter header has a digest
only. Replacing the product ID cannot change the signed controller model.

With `--native`, verification also compares all three embedded files byte
for byte with the originals. With `--simulate`, the verified transfer
boots in the same simulation test as the native image. This checks packaging
and simulated startup. It does not exercise a Matter network, device-side
installation or a physical bootloader. Set `CHIP_OTA_TOOL` when running
the host test suite to compare its synthetic containers with CHIP output.

## 3H primary slot

The stock bootloader's slot header and hand-off are described in
[STOCK_BOOTLOADER.md](STOCK_BOOTLOADER.md) sections 2, 4.2, 4.3 and 8.

| Offset | Contents |
|---|---|
| 0x000 | CRC, little-endian u32 |
| 0x004 | Total length from slot base, little-endian u32 |
| 0x008–0x1ff | Reserved, filled with 0xff by the packer; in a signed image 0x008–0x087 hold the signature block ([ESP32 image signing](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md), "Who made the image") and the rest stays 0xff |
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

### Startup and validation

The first table is used for [startup](HANDOFF.md). The runtime vector
table follows at `0x0800C400`. The loader calls the reset vector without
loading the stack pointer. The application's reset entry initializes the
stack before the normal Rust runtime starts.

[Packed-image tests](../sim/stock-bootloader/tests/test_packed_image.py)
check the CRC and header independently. With a local capture, the Unicorn
harness checks handoff from the primary slot and installation of a different
valid image from staging. On a 3H unit, transfers from the stock and companion
ESP32 firmware have both installed and started the Rust application.
[Boot attempts](BOOT_ATTEMPT.md) and [update entry](UPDATE_ENTRY.md)
explain recovery and flag handling. Signing and sender validation belong
to the [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md).
