# Build and test dependencies

The [Rust toolchain file](../../mcu/rust-toolchain.toml) selects the compiler,
Arm targets and LLVM tools. [Cargo.toml](../../mcu/Cargo.toml) defines the
workspace dependencies and [Cargo.lock](../../mcu/Cargo.lock) records the
resolved versions. Set `XTASK_LOCKED=1` to keep the lockfile fixed.
See [local validation](../validation/README.md) for setup commands.

| Component | Purpose and configuration |
| --- | --- |
| [Embedded configuration](../../mcu/products/purifier/catalogue.rs) | Product, board and [processor](../processors/README.md) declarations select peripherals. [Driver limits](../../mcu/crates/drivers/timing.rs) constrain the [bus resolver](../../mcu/crates/bus-config/src/). |
| [Embassy STM32](../../mcu/boards/purifier-boards/Cargo.toml) | F412RE, F103RC or F103RE peripheral definitions. The [board adapter](../../mcu/boards/purifier-boards/PORTS.md) reserves TIM2 for timekeeping when TIM5 drives the motor, or TIM5 on the other assemblies. |
| [OLED purifier runtime](../../mcu/apps/purifier/Cargo.toml) | Thread and interrupt executors, BASEPRI critical sections, Cortex-M runtime, selected board, controller, link and panel services |
| [Smartmi CortexSim probe](../../sim/cortexsim/firmware/fan_humidifier/Cargo.toml) | Simulation target for the [fan](../../mcu/apps/fan/Cargo.toml) and [humidifier](../../mcu/apps/humidifier/Cargo.toml) with the [shared UART link](../../mcu/crates/smartmi-link/Cargo.toml). |
| [OLED display](../../mcu/crates/ui/Cargo.toml) | Shared grayscale renderer and [heapless QR encoder](../../mcu/crates/pairing-qr/Cargo.toml). The compiled font data is in the repository. |
| [Build tools](../../mcu/xtask/Cargo.toml) | Host CLI, ELF inspection and image packing. [Cargo configuration](../../mcu/.cargo/config.toml) selects flip-link for `thumbv7em-none-eabihf`. Packing and release tests call `openssl`. The defect runner uses `git` and `patch`. |
| [CortexSim](../../sim/cortexsim/Cargo.toml) | Simulator for the board tests, pinned by revision in a workspace of its own. It is not a dependency of the firmware. |
| [CortexSim startup tests](../../sim/stock-bootloader/README.md) | The pinned simulator runs original applications across eight board profiles. The 3H loader tests compare the stand-in and the captured loader. [Register replay](../../mcu/boards/purifier-boards/PORTS.md) also uses LLVM tools, OpenSSL, object and gimli. |
| [Segment display firmware](../../mcu/apps/purifier/Cargo.toml) | The STM32F0 Cortex-M0 build uses the common application, [polled I/O](../../mcu/apps/purifier/src/runtime/cooperative/) and [its own linker script](../../mcu/apps/purifier/segments.x). It excludes the Embassy HAL. |
| [Display asset generator](../../mcu/crates/ui/assets/README.md) | A separate host workspace loads Inter through FreeType and reads the project artwork. Only generated tables enter the firmware. |

## Inspect one build

From `mcu/`, use the `Cargo flags` line printed by `inspect` for one purifier
at a time. These flags come from [the same resolver](../../mcu/xtask/src/board.rs)
used for ordinary builds. Choose the Arm target from the [build table](build-targets.md).

```sh
cargo xtask --locked inspect --product mb3
features=$(cargo xtask --locked inspect --product mb3 | sed -n 's/^ *Cargo flags *--features //p')
PURIFIER_PRODUCT=mb3 cargo tree --locked -p purifier --target thumbv7em-none-eabihf --features "$features" -e features
```

The [stand-ins](../../sim/standin/README.md) form a separate Rust workspace.
The [OLED gallery example](../../mcu/crates/ui/examples/gallery.rs) uses
ImageMagick 7 to encode its frames. Neither is required for application builds.
