# Image formats and boot addresses

A **native file** is the output of `cargo xtask pack`. It includes the
checksums and padding required by the product's [loader contract](../../mcu/loaders/purifier.rs).
A **distribution package** authenticates that file for one product. The
ESP32 checks the package and prepares the native file for the receiver.
Only the bytes defined by the loader contract reach the MCU.

[Build and sign](signing.md) · [Install](installation.md) · [Restore](recovery.md)

## From the ELF to a confirmed boot

```mermaid
flowchart TD
    ELF["Linked ELF<br/>Product and layout"]
    Native["Native file<br/>xtask pack"]
    Sim["CortexSim<br/>Native file + ELF"]
    Signed["MSIG v2 package<br/>512-byte envelope + native file"]
    Verify{"ESP32 verifies signature,<br/>product, version and file"}
    Stop["Reject before transfer"]
    Send["Select native bytes<br/>Apply receiver framing"]
    MCU["MCU receiver<br/>Install and restart"]
    Boot{"Same session<br/>91:4 and 91:5 match?"}
    Confirm["Boot confirmed"]
    Check["Boot unconfirmed<br/>Inspect both readings"]

    ELF --> Native
    Native --> Sim
    Native -->|Sign externally| Signed
    Signed --> Verify
    Verify -->|Fail| Stop
    Verify -->|Pass| Send
    Send --> MCU --> Boot
    Boot -->|Yes| Confirm
    Boot -->|No| Check

    classDef image fill:#ddf4ef,stroke:#167468,color:#142d2a
    classDef distribution fill:#e7f1ff,stroke:#356ba6,color:#112f50
    classDef warning fill:#ffebe9,stroke:#b5443d,color:#572520
    class Native,Sim,MCU,Confirm image
    class Signed,Verify,Send,Boot distribution
    class Stop,Check warning
```

The [ELF audit](../../mcu/xtask/src/purifier.rs) checks the selected
`PURIFIER_MODEL`, vector placement, reset entry, load segments and RAM.
A product with a loader handoff must also carry its
[`PURIFIER_HANDS_OVER` marker](update-entry.md#what-crosses-the-radio-link).
The [common packer](../../mcu/xtask/src/pack.rs) places file-backed segments
by physical load address. The [purifier adapter](../../mcu/xtask/src/purifier.rs)
fills gaps with `ff`, seals the file and verifies the result.
The [simulator](../../sim/cortexsim/README.md) consumes that file and uses
the matching ELF for symbols.

## Native files

The first two vector words contain the initial stack pointer and Thumb
reset entry. Offsets below start at byte zero of the **native file**.
The [memory resolver](../../mcu/products/purifier/memory.rs) derives the
linked addresses separately from the transfer lengths.

| Profile | Vector offset | First vector in flash | Native file |
| --- | ---: | --- | --- |
| [3H · mb3](../boards/purifier/ac-m6-b01.md) | 512 | `0x0800C200` | Slot including the OEM header, at most 212,992 bytes |
| [Elite · meb1](../boards/purifier/meb1-board.md) | 8 | `0x08008000` | Two header words, program and trailing CRC, at most 229,388 bytes |
| [4 · mb5](../boards/purifier/mb5-board.md) | 0 | `0x08008000` | 227,330 bytes |
| [4 Pro · vb4](../boards/purifier/ac-m15-sc-b01.md) | 0 | `0x08008000` | 227,330 bytes |
| [Smartmi · za1](../boards/purifier/za1-board.md) | 0 | `0x08002000` | 236,695 bytes |
| [3C · mb4](../boards/purifier/mb4-board.md) | 0 | `0x08002000` | 56,322 bytes, simulation only |
| [3C · mb4a](../boards/purifier/mb4a-board.md) | 0 | `0x08002000` | 56,322 bytes, simulation only |
| [4 Lite · rmb1](../boards/purifier/rmb1-board.md) | 0 | `0x08002000` | 56,322 bytes, simulation only |

**The 3H update flag at `0x08008000` overlaps the first vector of Elite,
4 and 4 Pro.** A passing native format check cannot establish identity.
The 4 and 4 Pro share their envelope, as do the three segment profiles.
Keep the selector with the file and check it against the authenticated
product before distribution.

## Transfers with an outer CRC

The [native codec](../../mcu/products/purifier/lib.rs) uses little-endian
fields. A trailing CRC-32 covers all preceding file bytes. The reflected
polynomial is `0xEDB88320`, with initial value zero and no final XOR.

- **Elite** stores the program CRC and length in two leading words.
  The program can occupy up to 229,376 bytes. The running application
  stages the entire file, including the prefix and trailing CRC.
- **4 and 4 Pro** use a 227,324-byte program filled with `ff` after the
  linked bytes. An 8-bit wrapping sum and a bytewise XOR of that padded
  program precede the four-byte CRC. **Smartmi** uses the same layout
  with a 236,689-byte padded program. The sender checks and omits the
  final CRC on these three profiles, then frames the remaining bytes.
- **3C and 4 Lite** use a 56,316-byte padded program ending just before
  `0x0800FBFC`, followed by the same six check bytes. These observed
  file lengths establish neither spare flash nor loader behaviour.
  The [development artifacts](../../mcu/xtask/src/artifacts.rs) are
  unsigned. All three profiles refuse MCU updates.

## Signed files

MSIG v2 adds a 512-byte distribution envelope to the complete native
file of each OLED product. [Signing and extraction](signing.md) detail
the fields, verification and compatibility with MSIG v1. The distribution
header stays on the ESP32. [Update entry](update-entry.md) explains
how the receiver is selected and what the MCU does before reset.

| Profile | Native bytes before XMODEM padding | Installed length reported by `91:4` |
| --- | ---: | --- |
| 3H | Complete slot | Slot length, including the native header |
| Elite | Complete file | Program length, excluding 8-byte prefix and 4-byte CRC |
| 4 and 4 Pro | 227,326 | 227,324 padded program bytes |
| Smartmi | 236,691 | 236,689 padded program bytes |

## 3H primary slot

The [original loader](bootloaders.md#2-flash-map-as-the-bootloader-uses-it)
expects a slot starting at `0x0800C000`. The two independent 512-byte
headers in the v2 package have different owners.

| Offset in v2 package | Offset in native file | Contents |
| --- | --- | --- |
| `0x000–0x1FF` | — | Distribution envelope verified and removed by the ESP32 |
| `0x200` | `0x000` | Little-endian CRC-32 of native bytes from offset 8 to the end |
| `0x204` | `0x004` | Little-endian length including the native header |
| `0x208–0x3FF` | `0x008–0x1FF` | 504 bytes of `ff` |
| `0x400` | `0x200` | Early vectors |
| `0x600` | `0x400` | Runtime vectors |

The maximum native length is `0x34000` bytes. A maximum-size v2 package
therefore occupies 213,504 bytes. The [slot verifier](../../mcu/crates/slot-image/src/lib.rs)
requires the declared length to equal the file length and fall between
`0x1001` and `0x34000`, a matching nonzero CRC and space for both initial
vectors. The stack pointer must be four-byte aligned and satisfy
`0x20000000 < SP <= 0x20040000`. The Thumb reset address must lie within
the image after those vectors. The ELF audit additionally checks the
linked stack against the [reserved memory](boot-attempt.md#the-record).

The packer rounds the minimum size up to `0x1004` bytes for word
alignment. Its default output is `target/pack/mb3.bin`. An explicit
`--out PATH` writes to the selected destination.

### Startup and validation

The loader calls the [early reset entry](handoff.md) using its own stack.
The application loads its stack before normal Rust startup and selects
the runtime table at `0x0800C400` after RAM initialisation.
[Packed-image tests](../../sim/stock-bootloader/application/slot.rs)
check the CRC and header independently. The [loader suite](../../sim/stock-bootloader/README.md)
separates public stand-ins from optional private capture tests.
[Hardware observations](../validation/units.md) apply only to the recorded
units and builds.

Run the host checks from `mcu/`.

```sh
cargo test --locked -p purifier-profiles -p slot-image -p xtask -p purifier-boards
cargo test --locked -p purifier --test linker
```
