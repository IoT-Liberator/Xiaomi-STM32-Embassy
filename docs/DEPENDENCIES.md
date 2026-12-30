# Build and test dependencies

The [Rust toolchain file](../mcu/rust-toolchain.toml) selects the compiler,
Arm targets and LLVM tools. [Cargo.toml](../mcu/Cargo.toml) defines the
workspace dependencies and [Cargo.lock](../mcu/Cargo.lock) records the
resolved versions. Set `XTASK_LOCKED=1` to keep the lockfile fixed.
See [local validation](LOCAL_VALIDATION.md) for setup commands.

| Component | Purpose and configuration |
| --- | --- |
| [Embassy STM32 on 3H](../mcu/boards/purifier-boards/Cargo.toml) | STM32F412RE peripheral access. TIM2 runs Embassy time. TIM5 drives the motor. |
| [Embassy STM32 on the other four OLED boards](../mcu/boards/purifier-boards/Cargo.toml) | F412RE, F103RC or F103RE feature graph per target. TIM5 runs Embassy time. [Clock adjustments](../mcu/boards/purifier-boards/PORTS.md) belong to the port. |
| [OLED purifier runtime](../mcu/apps/purifier/Cargo.toml) | Thread and interrupt executors, BASEPRI critical sections, Cortex-M runtime, selected board, controller, link and panel services |
| [Smartmi CortexSim probe](../sim/cortexsim/firmware/fan_humidifier/Cargo.toml) | Simulation target for the [fan](../mcu/apps/fan/Cargo.toml) and [humidifier](../mcu/apps/humidifier/Cargo.toml) with the [shared UART link](../mcu/crates/smartmi-link/Cargo.toml). |
| [OLED display](../mcu/crates/ui/Cargo.toml) | Shared grayscale renderer and [heapless QR encoder](../mcu/crates/pairing-qr/Cargo.toml). The compiled font data is in the repository. |
| [Build tools](../mcu/xtask/Cargo.toml) | Host CLI, ELF inspection and image packing. [Cargo configuration](../mcu/.cargo/config.toml) selects flip-link for `thumbv7em-none-eabihf`. Packing and release tests call `openssl`. The defect runner uses `git` and `patch`. |
| [CortexSim](../sim/cortexsim/Cargo.toml) | Simulator for the board tests, pinned by revision in a workspace of its own. It is not a dependency of the firmware. |
| [CortexSim startup tests](../sim/stock-bootloader/README.md) | The pinned simulator runs original applications across eight board profiles. The 3H loader tests compare the stand-in and the captured loader. [Register replay](../mcu/boards/purifier-boards/PORTS.md) also uses LLVM tools, OpenSSL, object and gimli. |
| [Segment display firmware](../mcu/apps/purifier/Cargo.toml) | The STM32F0 Cortex-M0 build uses the common application, [polled I/O](../mcu/apps/purifier/src/runtime/segments/) and [its own linker script](../mcu/apps/purifier/segments.x). It excludes the Embassy HAL. |
| [Display asset generator](../mcu/crates/ui/assets/README.md) | A separate host workspace loads Inter through FreeType and reads the project artwork. Only generated tables enter the firmware. |

## Inspect one build

From `mcu/`, inspect the resolved features for one MCU at a time.

```sh
cargo tree --locked -p purifier --target thumbv7em-none-eabihf --features mb3 -e features
cargo tree --locked -p purifier --target thumbv7em-none-eabihf --features za1 -e features
cargo tree --locked -p purifier --target thumbv6m-none-eabi --features rmb1 -e features
```

The [stand-ins](../sim/standin/README.md) form a separate Rust workspace.
The [OLED gallery example](../mcu/crates/ui/examples/gallery.rs) uses
ImageMagick 7 to encode its frames. Neither is required for application builds.
