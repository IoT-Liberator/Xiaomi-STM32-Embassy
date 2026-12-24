# Xiaomi-STM32-Embassy

Rust and Embassy firmware for five air purifier controllers. The MCU reads
sensors, controls the fan, drives the OLED and handles local input. A separate
Wi-Fi processor communicates with the MCU over MIIO UART.

**The 3H has a firmware build and a simulator. Elite, 4, 4 Pro and Smartmi
are emulator targets only.** Each board has its own pin assignments, clocks
and image layout. Select one model per build.

The [0.9.1 downloads](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/releases/tag/v0.9.1)
include `app-3h.signed.slot.bin` for the 3H and a separate archive for the simulator.
Check the files against `SHA256SUMS`. See [image formats](docs/IMAGE_FORMAT.md)
for the difference between a 3H slot and a simulator transfer.

| Xiaomi 3H · Auto | Rust · Auto | ESP32 update | Factory reset | Pairing demo |
| :---: | :---: | :---: | :---: | :---: |
| ![Xiaomi 3H showing PM2.5 of 12](docs/images/3h/xiaomi/auto-12.png) | ![Rust showing the same reading](sim/golden/ui/main_pm12.png) | ![Update at 42 percent](sim/golden/ui/update.png) | ![Two-key hold and factory reset countdown](docs/images/3h/factory-reset.gif) | ![Illustrative QR with an all-zero manual code](sim/golden/ui/qr_pairing.png) |

[**Open the OLED gallery**](docs/UI_GALLERY.md) for the original screens
of all five models beside the Rust UI,
animated button holds and examples of the pairing and update screens.
The example QR contains `0000-000-0000` and cannot commission a device.

## Supported boards

| Purifier | MIIO model | Selector | CPU clock | OLED | Pin map |
| --- | --- | --- | ---: | --- | --- |
| 3H | `zhimi.airpurifier.mb3` | `mb3` (default) | 56 MHz | SSD1327 | [AC-M6-B01](docs/PINMAP_AC-M6-B01.md) |
| Elite | `zhimi.airp.meb1` | `meb1` | 72 MHz | SSD1327 | [Elite](docs/PINMAP_MEB1.md) |
| 4 | `zhimi.airp.mb5` | `mb5` | 72 MHz | SSD1327 | [4](docs/PINMAP_MB5.md) |
| 4 Pro | `zhimi.airp.vb4` | `vb4` | 72 MHz | SSD1327 | [4 Pro](docs/PINMAP_VB4.md) |
| Smartmi | `zhimi.airpurifier.za1` | `za1` | 120 MHz | SSD1320 | [Smartmi](docs/PINMAP_ZA1.md) |

The pin maps distinguish assignments confirmed by inference from electrical
measurements. The 3H firmware has run on a physical purifier. See the
[board comparison](docs/PURIFIER_PROFILES.md) for what has been tested
on each target.

## What changes with the Rust firmware

- **[AutoCurve](docs/AUTO_CURVE.md)** can replace the 3H's six Auto bands and
  fixed Sleep speed with a continuous response to the one-minute PM2.5 average.
  Auto and Sleep each have a curve, offset and speed cap. The default 3H
  build keeps the original response. The `sim-curve-forced` variant exercises
  the continuous curve in the simulator.
- **[One display](docs/UI_GALLERY.md)** for all five models. Icons follow what the
  unit can do, and the alerts for the fan, door and cover show the unit itself.
- **[Update progress](docs/UI_GALLERY.md#update-progress)** adds a bar and
  the highest percentage reported by the ESP32. Without a percentage the
  bar stays empty. The MCU's own firmware transfer has no percentage.
- **[MIIO extensions by board and sensor](docs/MIIO_EXTENSIONS.md#applicability)**
  cover pairing, diagnostics, extra particle readings and conditional controls.
  A compatible host probes `91:1` and reads `91:2` to discover capabilities.
  The table lists prerequisites and effects for every service 91 property.

## Run the host tests

Install Rust through rustup. The [toolchain file](mcu/rust-toolchain.toml)
selects the compiler and Arm target. From the repository root, run

```sh
cd mcu
cargo xtask test --locked
```

Host tests run without a purifier or ESP32 SDK. Tests against private
captures skip those comparisons when the files are absent.

## Build a controller

Run the remaining commands in `mcu/`. Install the linker once.

```sh
cargo install flip-link --version 0.1.12 --locked
export XTASK_LOCKED=1
cargo xtask build --release --board mb3
cargo xtask size --board mb3
```

Replace `mb3` with any selector in the table for a different build.
The [workspace guide](mcu/README.md) lists output paths and feature choices.
Only `mb3` produces a [3H slot image](docs/IMAGE_FORMAT.md) for the original
bootloader. **Do not flash an ELF, `boot-3h` or a `*.sim.bin` transfer.**

## Run a virtual purifier

The tests run on [CortexSim](https://github.com/IoT-Liberator/CortexSim), which Cargo
builds from a pinned revision. For example, to pack and verify Elite and run
its local tests, use

```sh
cargo xtask pack --board meb1
cargo xtask verify --board meb1 target/pack/meb1.sim.bin
cargo xtask sim --board meb1
```

For the 3H suites, run `cargo xtask sim --board mb3`. The four other targets
boot both the ELF and the payload from a verified transfer, using a simulated
MIIO peer. You can also [verify a signed transfer](docs/IMAGE_FORMAT.md#signed-simulator-transfers)
or [boot it from a Matter OTA simulator file](docs/IMAGE_FORMAT.md#matter-ota-containers-for-the-simulator).
These tests do not establish that a physical bootloader accepts the image.

## Documentation

- [Release notes](CHANGELOG.md) list the supported targets, version fields and hardware limits.
- [Documentation index](docs/README.md) groups the hardware, driver, control,
  protocol and test references by task and model.
- [Motor supervision](docs/SUPERVISOR.md) explains how door contacts, speed
  limits and tachometer feedback affect a fan request.
- [Local validation](docs/LOCAL_VALIDATION.md) covers the host, emulator and
  [3H bootloader harness](sim/stock-bootloader/README.md).
- [MIIO and service 91](docs/LINK_SERVICE.md) describe the serial connection.
  [Xiaomi-ESP32-Matter](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
  contains the Wi-Fi and Matter firmware. The 3H can retain its original
  MCU application. [Two-processor tests](docs/END_TO_END_SIMULATION.md)
  currently cover the 3H.

## License

The Rust workspace uses the [Apache License 2.0](LICENSE).
The display includes glyphs generated from Inter. See the
[font notice](mcu/crates/ui-3h/assets/LICENSE-OFL-copyright.txt) and
[display asset notes](docs/UI_OLED.md).
