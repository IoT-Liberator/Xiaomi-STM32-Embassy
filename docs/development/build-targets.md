# MCU build targets

Run `cargo xtask` from [the Rust workspace](../../mcu/README.md). Each of the
five OLED purifiers has one optimized build for `thumbv7em-none-eabihf`.
The simulator runs its packed file.
The two 3C revisions and 4 Lite use `thumbv6m-none-eabi` in the same workspace.
The selector determines the controller, serial identity, linker map and packaging.

The [table of unit runs](../validation/units.md) says which model has run on a real unit and
decides what a release may carry.

| Selector | Application | Peripheral definitions | Embassy timer | Fan output |
| --- | --- | --- | --- | --- |
| [mb3](../boards/purifier/ac-m6-b01.md) | `purifier` | STM32F412RE | TIM2 | TIM5 CH2 |
| [meb1](../boards/purifier/meb1-board.md) | `purifier` | STM32F412RE | TIM5 | TIM3 CH2 |
| [mb5](../boards/purifier/mb5-board.md) | `purifier` | STM32F103RC | TIM5 | TIM2 CH2 |
| [vb4](../boards/purifier/ac-m15-sc-b01.md) | `purifier` | STM32F103RC | TIM5 | TIM4 CH3 |
| [za1](../boards/purifier/za1-board.md) | `purifier` | STM32F103RE | TIM5 | TIM2 CH2 |

The last three selectors use the STM32F103 peripheral descriptions for GD32
devices with a Cortex-M4F core. The [board adapter](../../mcu/boards/purifier-boards/PORTS.md)
sets the effective clock rates and peripheral timing. STM32F103 support alone
does not configure the GD32 PLL at those rates.

## Segment display controllers

| Selector | Application | Peripheral model | Millisecond clock | Fan output |
| --- | --- | --- | --- | --- |
| [mb4](../boards/purifier/mb4-board.md) | `purifier` | STM32F030C8 | TIM6 | TIM3 CH3 |
| [mb4a](../boards/purifier/mb4a-board.md) | `purifier` | STM32F030C8 | TIM6 | TIM3 CH3 |
| [rmb1](../boards/purifier/rmb1-board.md) | `purifier` | STM32F030C8 | TIM6 | TIM14 CH1 |

The [polling adapter](../../mcu/apps/purifier/src/runtime/cooperative/mod.rs) fits the
8 KiB SRAM model. Check the [simulator limits](../../sim/cortexsim/firmware/segmented/README.md#limits)
before interpreting a result. The exact silicon and loader require physical evidence.

## Inspect a declaration

Use the selector from the [product directory](../products/README.md). The
[inspection tool](../../mcu/xtask/src/inspect.rs) uses the same
[resource plan](../architecture/resources.md) as the firmware. Inspecting a
fan or humidifier reports observed probe wiring and an unverified loader.

```sh
cargo xtask inspect --product mb3 --explain
cargo xtask inspect --product rmb1 --explain
cargo xtask inspect --product za5
```

For a purifier, the report includes clock rates, devices and addresses,
serial timing, timer and PWM assignments, DMA lanes, interrupts, cutoff
routes and memory regions. Use `--explain` for the divisor arithmetic and
the constraints behind the bindings. With a matching ELF from the build
command below, inspect linked usage as well.

```sh
cargo xtask inspect --product mb3 --elf target/mb3/thumbv7em-none-eabihf/release/purifier
```

Supply `--observed-stack-bytes N` only with a matching measured high-water
mark in bytes. Remaining stack space describes that workload. A linked
capacity alone cannot predict runtime demand.

## Outputs

Paths are relative to `mcu/`. `<board>` is a selector from either table. Use the corresponding Arm target.

| Command | Result |
| --- | --- |
| `cargo xtask build --board <board>` | `target/<board>/<target>/release/purifier` |
| `cargo xtask pack --board <board>` | `target/pack/<board>.bin`. `--out PATH` names another place. Refuses a file that holds a source path of the build machine. Prints the SHA-256 |
| `cargo xtask sim --board <board>` | Packs, then runs the [scenarios](../../sim/cortexsim/README.md) of the board on that file |
| `cargo xtask verify --product <id> FILE` | Checks the [native file format](../firmware/image-formats.md#native-files) |
| `cargo xtask extract --product <id> FILE --public-key KEY --out NEW_FILE` | [Authenticates a package](../firmware/signing.md) and writes the complete native file before transport framing |
| `cargo xtask artifacts --out DIR` | [Unsigned development files](../../mcu/xtask/src/artifacts.rs) for all eight selectors in an empty directory |
| `cargo xtask release --public-key KEY FILE... --out DIR` | Collects a release in an empty directory: signed copies of [files that ran on a unit](../validation/units.md) as `<board>.signed.bin`, the public key and `SHA256SUMS` |

Single-image commands require an explicit `--product` or `--board`.
Workspace commands such as `test`, `lint` and `artifacts` need no selector.
`check-board` checks the purifier application with the same target and
selected features as a full build. Use `faults` to check the fault entry in the ELF,
and `size` to check flash usage. `pack` checks the HardFault stack switch on
every board and the two startup tables on the 3H. An image names the
commit it was built from in [`91:5`](../protocols/service-91/README.md#faults-and-identity),
when Git reports no changes to tracked files. None of these commands installs firmware. Keep
the original bootloader.

## Smartmi simulation targets

The [fan](../apps/fan/README.md) and [humidifier](../apps/humidifier/README.md) are separate Rust
application libraries with [Smartmi board profiles](../boards/smartmi.md).
CA4 uses the humidifier application, and ZA3, ZA4 and ZA5 use the fan
application. The [CortexSim probe](../../sim/cortexsim/firmware/fan_humidifier/README.md) links those libraries
for `thumbv6m-none-eabi` and loads the resulting ELF with a synthetic reset
handoff. The ELF is for simulation only. Run the
[Smartmi validation commands](../validation/README.md#smartmi-fans-and-humidifier)
for the host and probe builds.

## Wi-Fi processor

The [ESP32 repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the Matter and Wi-Fi targets. Its model catalog does not select the
MCU firmware here. The [two-processor setup](../simulation/paired-controllers.md)
pairs the five OLED profiles with the companion at its pinned MCU revision.
The [segment scenarios](../../sim/cortexsim/tests/segmented.rs) here use a synthetic radio.
