# MCU build targets

Run `cargo xtask` from [the Rust workspace](../mcu/README.md). Select a
single board per command so Cargo resolves one set of peripheral features.
All Arm builds target `thumbv7em-none-eabihf`. The selector determines the
controller, serial identity, linker map and packaging rules.

| Selector | Application | Peripheral definitions | Embassy timer | Fan output | Build type |
| --- | --- | --- | --- | --- | --- |
| [mb3](PINMAP_AC-M6-B01.md) | `app-3h` | STM32F412RE | TIM2 | TIM5 CH2 | 3H release or simulation |
| [meb1](PINMAP_MEB1.md) | `app-purifier` | STM32F412RE | TIM5 | TIM3 CH2 | Emulator |
| [mb5](PINMAP_MB5.md) | `app-purifier` | STM32F103RC | TIM5 | TIM2 CH2 | Emulator |
| [vb4](PINMAP_VB4.md) | `app-purifier` | STM32F103RC | TIM5 | TIM4 CH3 | Emulator |
| [za1](PINMAP_ZA1.md) | `app-purifier` | STM32F103RE | TIM5 | TIM2 CH2 | Emulator |

The last three selectors use the F103 peripheral descriptions for GD32
devices with a Cortex-M4F core. The [board adapter](../mcu/boards/purifier-ports/PORTS.md)
sets the effective clock rates and peripheral timing. F103 support alone
does not configure the GD32 PLL at those rates.

## Outputs

Paths are relative to `mcu/`. In this table, `<target>` is
`thumbv7em-none-eabihf` and `<board>` is one of the four emulator selectors.

| Command | Output |
| --- | --- |
| `cargo xtask build --release` | `target/<target>/release/app-3h` and the experimental `boot-3h` placeholder |
| `cargo xtask build --release --sim` | `target/sim/<target>/release/app-3h` |
| `cargo xtask build --release --board <board>` | `target/sim-<board>/<target>/release/app-purifier` |
| `cargo xtask pack` | `target/pack/app-3h.slot.bin` |
| `cargo xtask pack --board <board>` | `target/pack/<board>.sim.bin` |
| `cargo xtask pack --board vb4 --unit` | `target/pack/vb4.unit.bin`, for a [real 4 Pro](UPDATE_ENTRY.md#4-pro) |

Omitting the selector chooses `mb3`. The other targets always build for
simulation. `check-board` checks [pin traits](../mcu/boards/pin-probe/)
on those targets. `build` also links the application and checks its ELF.
`pack` and `verify` work on [local files](IMAGE_FORMAT.md). None of these
commands installs firmware. Keep the original bootloader on 3H.

## Wi-Fi processor

The [ESP32 repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the Matter and Wi-Fi targets. Its model catalog does not select the
MCU firmware here. The [two-processor setup](END_TO_END_SIMULATION.md)
pairs a 3H build with the companion's pinned MCU revision.
