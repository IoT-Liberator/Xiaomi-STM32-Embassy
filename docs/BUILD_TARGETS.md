# MCU build targets

Run `cargo xtask` from [the Rust workspace](../mcu/README.md). Each OLED
board has one optimized build and the simulator runs its packed file.
These five images target `thumbv7em-none-eabihf`.
The selector determines the controller, serial identity, linker map and
packaging rules.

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

## Segment display simulations

The [simulation build script](../sim/cortexsim/firmware/segmented/build.sh) builds
`mb4`, `mb4a` and `rmb1` for `thumbv6m-none-eabi` on CortexSim's STM32F0
Cortex-M0 model. It uses the common purifier application with a passive pin map
and a [simulation reset entry](../sim/cortexsim/firmware/segmented/src/main.rs).
These profiles are outside packaging and release selection.

## Outputs

Paths are relative to `mcu/`. `<board>` is a selector from the table above and
`<target>` is `thumbv7em-none-eabihf`.

| Command | Result |
| --- | --- |
| `cargo xtask build --board <board>` | `target/<board>/<target>/release/purifier` |
| `cargo xtask pack --board <board>` | `target/pack/<board>.bin`. `--out PATH` names another place. Refuses a file that holds a source path of the build machine. Prints the SHA-256 |
| `cargo xtask sim --board <board>` | Packs, then runs the [scenarios](../sim/cortexsim/README.md) of the board on that file |
| `cargo xtask verify --board <board> FILE` | Checks the [format](IMAGE_FORMAT.md) of a file |
| `cargo xtask release --public-key KEY FILE... --out DIR` | Collects a release in an empty directory: signed copies of [files that ran on a unit](UNITS.md) as `<board>.signed.bin`, the public key and `SHA256SUMS` |

Omitting the selector chooses `mb3`. `check-board` compiles the board crate
alone. That checks the pin routes, except those of the lights and the buzzer
of 4, 4 Pro and Smartmi. Use `faults` to check the fault entry in the ELF,
and `size` to check flash usage. `pack` checks the HardFault stack switch on
every board and the two startup tables on the 3H. An image names the
commit it was built from in [`91:5`](MIIO_EXTENSIONS.md#faults-and-identity),
when Git reports no changes to tracked files. None of these commands installs firmware. Keep
the original bootloader.

## Wi-Fi processor

The [ESP32 repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the Matter and Wi-Fi targets. Its model catalog does not select the
MCU firmware here. The [two-processor setup](END_TO_END_SIMULATION.md)
pairs the builds of all five boards with the companion, at the MCU revision it pins.
