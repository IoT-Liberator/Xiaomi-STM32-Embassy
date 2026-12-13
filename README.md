# Xiaomi-STM32-Embassy

Rust and Embassy firmware for the **STM32F412RE in the Mi Air Purifier 3H**.
The controller reads the particle, temperature and humidity sensors, drives
the fan and OLED, handles the buttons and filter, and supervises the door
and motor. It exchanges MIIO messages with the ESP32 over UART.

| What you want to do | Where to start |
| --- | --- |
| Build or test the 3H controller | [Rust workspace](mcu/README.md) |
| Run a virtual purifier without hardware | [Renode setup](sim/renode/README.md) |
| Understand the board and its control loop | [Pin map](docs/rust-rewrite/PINMAP_AC-M6-B01.md) · [Supervisor](docs/rust-rewrite/SUPERVISOR.md) |
| Add Matter or build the Wi-Fi firmware | [IoT-Liberator/Xiaomi-ESP32-Matter](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter) |

The two processors have separate firmware images. The 3H can keep its
original STM32 application when using the companion ESP32 firmware.
The **Mi Robot Vacuum-Mop Essential (MJSTG1)** keeps its original Amicro
controller. Its ESP32 support lives in the companion repository.

## Start with the host tests

Install Rust through rustup. From a checkout of this repository, run

```sh
cd mcu
cargo test --locked
```

The [toolchain file](mcu/rust-toolchain.toml) selects Rust 1.99.1 and the
Arm target. The tests run locally without a purifier or an ESP32 SDK.
Tests that compare against private device captures skip those comparisons
when the files are absent.

## Build the controller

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

## Test the update path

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
