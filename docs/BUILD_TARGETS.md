# MCU build targets

Run `cargo xtask` from [the Rust workspace](../mcu/README.md). Each of the
five OLED purifiers has one optimized build for `thumbv7em-none-eabihf`.
The simulator runs its packed file.
The two 3C revisions and 4 Lite use `thumbv6m-none-eabi` in the same workspace.
The selector determines the controller, serial identity, linker map and packaging.

The [table of unit runs](UNITS.md) says which model has run on a real unit and
decides what a release may carry.

| Selector | Application | Peripheral definitions | Embassy timer | Fan output |
| --- | --- | --- | --- | --- |
| [mb3](PINMAP_MB3.md) | `purifier` | STM32F412RE | TIM2 | TIM5 CH2 |
| [meb1](PINMAP_MEB1.md) | `purifier` | STM32F412RE | TIM5 | TIM3 CH2 |
| [mb5](PINMAP_MB5.md) | `purifier` | STM32F103RC | TIM5 | TIM2 CH2 |
| [vb4](PINMAP_VB4.md) | `purifier` | STM32F103RC | TIM5 | TIM4 CH3 |
| [za1](PINMAP_ZA1.md) | `purifier` | STM32F103RE | TIM5 | TIM2 CH2 |

The last three selectors use the STM32F103 peripheral descriptions for GD32
devices with a Cortex-M4F core. The [board adapter](../mcu/boards/purifier-boards/PORTS.md)
sets the effective clock rates and peripheral timing. STM32F103 support alone
does not configure the GD32 PLL at those rates.

## Segment display controllers

| Selector | Application | Peripheral model | Millisecond clock | Fan output |
| --- | --- | --- | --- | --- |
| [mb4](PINMAP_MB4.md) | `purifier` | STM32F030C8 | TIM6 | TIM3 CH3 |
| [mb4a](PINMAP_MB4A.md) | `purifier` | STM32F030C8 | TIM6 | TIM3 CH3 |
| [rmb1](PINMAP_RMB1.md) | `purifier` | STM32F030C8 | TIM6 | TIM14 CH1 |

The [polling adapter](../mcu/apps/purifier/src/runtime/segments/mod.rs) fits the
8 KiB SRAM model. Check the [simulator limits](../sim/cortexsim/firmware/segmented/README.md#limits)
before interpreting a result. The exact silicon and loader require physical evidence.

## Outputs

Paths are relative to `mcu/`. `<board>` is a selector from either table. Use the corresponding Arm target.

| Command | Result |
| --- | --- |
| `cargo xtask build --board <board>` | `target/<board>/<target>/release/purifier` |
| `cargo xtask pack --board <board>` | `target/pack/<board>.bin`. `--out PATH` names another place. Refuses a file that holds a source path of the build machine. Prints the SHA-256 |
| `cargo xtask sim --board <board>` | Packs, then runs the [scenarios](../sim/cortexsim/README.md) of the board on that file |
| `cargo xtask verify --board <board> FILE` | Checks the [format](IMAGE_FORMAT.md) of a file |
| `cargo xtask artifacts --out DIR` | [Unsigned development files](../mcu/xtask/src/artifacts.rs) for all eight selectors in an empty directory |
| `cargo xtask release --public-key KEY FILE... --out DIR` | Collects a release in an empty directory: signed copies of [files that ran on a unit](UNITS.md) as `<board>.signed.bin`, the public key and `SHA256SUMS` |

Single-image commands require an explicit `--board`. Workspace commands such as `test`, `lint` and `artifacts` need no selector. `check-board` compiles the OLED board crate or the polled firmware. That checks the pin routes, except those of the lights and the buzzer
of 4, 4 Pro and Smartmi. Use `faults` to check the fault entry in the ELF,
and `size` to check flash usage. `pack` checks the HardFault stack switch on
every board and the two startup tables on the 3H. An image names the
commit it was built from in [`91:5`](MIIO_EXTENSIONS.md#faults-and-identity),
when Git reports no changes to tracked files. None of these commands installs firmware. Keep
the original bootloader.

## Smartmi simulation targets

The [fan](FAN.md) and [humidifier](HUMIDIFIER.md) are separate Rust
application libraries with [Smartmi board profiles](SMARTMI_BOARDS.md).
CA4 uses the humidifier application, and ZA3, ZA4 and ZA5 use the fan
application. The [CortexSim probe](../sim/cortexsim/firmware/fan_humidifier/README.md) links those libraries
for `thumbv6m-none-eabi` and loads the resulting ELF with a synthetic reset
handoff. The ELF is for simulation only. Run the
[Smartmi validation commands](LOCAL_VALIDATION.md#smartmi-fans-and-humidifier)
for the host and probe builds.

## Wi-Fi processor

The [ESP32 repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the Matter and Wi-Fi targets. Its model catalog does not select the
MCU firmware here. The [two-processor setup](END_TO_END_SIMULATION.md)
pairs the five OLED profiles with the companion at its pinned MCU revision.
The [segment scenarios](../sim/cortexsim/tests/segmented.rs) here use a synthetic radio.
