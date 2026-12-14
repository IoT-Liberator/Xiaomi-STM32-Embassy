# Xiaomi-STM32-Embassy

One Rust and Embassy workspace supports five air purifier controllers.
The **Mi Air Purifier 3H** has a firmware build for its STM32F412RE and
a simulator. **Elite, 4, 4 Pro and Smartmi** have emulator builds only.
Each board needs its own binary because the pins, clocks and boot addresses differ.

| Purifier | MIIO model | Build selector | Clock | OLED | Output |
| --- | --- | --- | ---: | --- | --- |
| 3H | `zhimi.airpurifier.mb3` | `mb3` (default) | 56 MHz | SSD1327 | 3H slot and simulator |
| Elite | `zhimi.airp.meb1` | `meb1` | 72 MHz | SSD1327 | Simulator |
| 4 | `zhimi.airp.mb5` | `mb5` | 72 MHz | SSD1327 | Simulator |
| 4 Pro | `zhimi.airp.vb4` | `vb4` | 72 MHz | SSD1327 | Simulator |
| Smartmi | `zhimi.airpurifier.za1` | `za1` | 120 MHz | SSD1320 | Simulator |

The controller reads sensors, drives the fan and OLED, handles buttons
and exchanges MIIO messages with a Wi-Fi processor over UART. The
[controller profiles](docs/rust-rewrite/PURIFIER_PROFILES.md) describe
shared code, hardware assumptions and what the tests exercise.

| What you want to do | Where to start |
| --- | --- |
| Build a controller or run host tests | [Rust workspace](mcu/README.md) |
| Run a virtual purifier without hardware | [Renode setup](sim/renode/README.md) |
| Inspect pins and motor supervision | [Four emulator boards](mcu/boards/purifier-ports/PORTS.md) · [3H pin map](docs/rust-rewrite/PINMAP_AC-M6-B01.md) · [Supervisor](docs/rust-rewrite/SUPERVISOR.md) |
| Add Matter or build the Wi-Fi firmware | [IoT-Liberator/Xiaomi-ESP32-Matter](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter) |

The two processors have separate firmware images. The 3H can keep its
original STM32 application when using the companion ESP32 firmware.
The **Mi Robot Vacuum-Mop Essential (MJSTG1)** keeps its original Amicro
controller. Its ESP32 support lives in the companion repository.

## Start with the host tests

Install Rust through rustup. From a checkout of this repository, run

```sh
cd mcu
cargo xtask test --locked
```

The [toolchain file](mcu/rust-toolchain.toml) selects Rust 1.99.1 and the
Arm target. The tests run locally without a purifier or an ESP32 SDK.
Tests that compare against private device captures skip those comparisons
when the files are absent.

## Simulate Elite, 4, 4 Pro or Smartmi

Install [Renode and its test tools](sim/renode/README.md) and flip-link.
Run these commands in `mcu/`. Substitute any selector from the four simulator
rows above.

```sh
cargo install flip-link --version 0.1.12 --locked
export XTASK_LOCKED=1
cargo xtask build --release --board meb1
cargo xtask pack --board meb1
cargo xtask verify --board meb1 target/pack/meb1.sim.bin
cargo xtask sim --board meb1
```

The local suite boots the ELF and the payload extracted from a verified
transfer. It uses a simulated MIIO host. The ESP32 firmware for the 3H
only accepts the 3H identity. The other four boards have no installation
or update implementation. **Keep the `*.sim.bin` files in the emulator.**
A valid checksum cannot establish acceptance by a physical bootloader.

## Build the 3H controller

Continue in `mcu/`. The Arm build uses flip-link. Install it once, then
build the firmware and check its memory budget.

```sh
cargo install flip-link --version 0.1.12 --locked
export XTASK_LOCKED=1
cargo xtask build --release
cargo xtask size
```

The application ELF is `target/thumbv7em-none-eabihf/release/app-3h`.
The original bootloader stays on the device. It expects a [packed slot
image](docs/rust-rewrite/IMAGE_FORMAT.md) with a 512-byte header.
**Do not flash the ELF or the experimental `boot-3h` placeholder.**
The commands above only build and inspect local files.

## Test the 3H update path

- [Local validation](docs/rust-rewrite/LOCAL_VALIDATION.md) covers the host
  suite, the packed application and Renode. The [bootloader harness](sim/stock-bootloader/README.md)
  can use [stand-in firmware](sim/standin/) without a manufacturer dump.
- The [MIIO extensions](docs/MIIO_EXTENSIONS.md) describe service 91, which
  the ESP32 probes to discover the additional controller features.
- The [two-processor simulation](docs/rust-rewrite/END_TO_END_SIMULATION.md#8-the-real-esp32-image-in-esp-emu-joined-to-the-simulated-mcu)
  runs the ESP32 image in esp-emu and the STM32 application in Renode.
  The ESP32 repository [pins the controller revision](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/mcu-revision.txt)
  for that test. Use its [setup instructions](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/e2e/README.md)
  when testing both processors together.

## Project history and licensing

This workspace started from `AirPurifier3H-Matter` revision
`6292c31868fa5671063a2ea09a850d2fd9d341e9`. The [implementation notes](docs/rust-rewrite/PROGRESS.md)
describe the components and the hardware tests performed during development.

The Rust workspace uses the [Apache License 2.0](LICENSE).
The display includes glyphs generated from Inter. See the [font notice](mcu/crates/ui-3h/assets/LICENSE-OFL-copyright.txt)
and [display asset notes](docs/rust-rewrite/UI_OLED.md).
