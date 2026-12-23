# Build and test dependencies

The [Rust toolchain file](../mcu/rust-toolchain.toml) selects the compiler,
Arm target and LLVM tools. [Cargo.toml](../mcu/Cargo.toml) defines the
workspace dependencies and [Cargo.lock](../mcu/Cargo.lock) records the
resolved versions. Set `XTASK_LOCKED=1` to keep the lockfile fixed.
See [local validation](LOCAL_VALIDATION.md) for setup commands.

| Component | Purpose and configuration |
| --- | --- |
| [Embassy STM32 on 3H](../mcu/boards/board-3h/Cargo.toml) | STM32F412RE peripheral access. TIM2 runs Embassy time. TIM5 drives the motor. |
| [Embassy STM32 on the four emulator targets](../mcu/boards/purifier-ports/Cargo.toml) | F412RE, F103RC or F103RE feature graph per target. TIM5 runs Embassy time. [Clock adjustments](../mcu/boards/purifier-ports/PORTS.md) belong to the port. |
| [3H application](../mcu/apps/app-3h/Cargo.toml) | Cortex-M runtime, Embassy executors, board-specific critical sections, UART and RTT diagnostics |
| [Shared simulator application](../mcu/apps/app-purifier/Cargo.toml) | Thread executor, Cortex-M runtime, selected board, controller, link and panel services |
| [Display](../mcu/crates/ui/Cargo.toml) | Shared grayscale renderer and [heapless QR encoder](../mcu/crates/pairing-qr/Cargo.toml). The compiled font data is in the repository. |
| [Build tools](../mcu/xtask/Cargo.toml) | Host CLI, ELF inspection and image packing. [Cargo configuration](../mcu/.cargo/config.toml) selects flip-link for Arm. |
| [CortexSim](../sim/cortexsim/Cargo.toml) | Simulator for the board tests, pinned by revision in a workspace of its own. It is not a dependency of the firmware. |
| [Unicorn](../sim/stock-bootloader/requirements.txt) | Pinned Python dependencies for the 3H boot harness. [Register replay](../mcu/boards/purifier-ports/PORTS.md) uses Unicorn and LLVM tools. |

## Inspect one build

From `mcu/`, inspect the resolved features for one MCU at a time.

```sh
cargo tree --locked -p app-3h --target thumbv7em-none-eabihf -e features
cargo tree --locked -p app-purifier --target thumbv7em-none-eabihf --features za1 -e features
```

The [stand-ins](../sim/standin/README.md) form a separate Rust workspace.
The [gallery example](../mcu/crates/ui-3h/examples/gallery.rs) uses
ImageMagick 7 to encode its frames. Neither is required for application builds.
