# 3H bootloader and application stand-ins

**Simulation only. Never flash or distribute these binaries as device firmware.**
These two Rust programs let the [3H end-to-end simulation](../../docs/simulation/paired-controllers.md)
exercise updates without manufacturer binaries. They model the AC-M6-B01
only. The [original firmware startup tests](../stock-bootloader/README.md#original-firmware-startup)
use the captured 3H loader and start the other seven applications directly.

| Image | Target region | Role |
| --- | --- | --- |
| [`boot-standin`](src/bin/boot.rs) | [Sectors 0–1](boot.x) at `0x08000000` | Boot decision, application handoff, update window and 128-byte XMODEM receiver |
| [`stock-app-standin`](src/bin/stock_app.rs) | [Primary application](app.x) at `0x0800C200` | Polls a serial peer and requests entry into the loader |

The [shared code](src/lib.rs) supplies the minimal timer, UART and flash
operations. The application has no fan, sensors or MIIO property map.
The programs implement the behaviour described in the
[3H bootloader reference](../../docs/firmware/bootloaders.md). They contain
no original manufacturer code or data.

## Local build and tests

This [Cargo workspace](Cargo.toml) is separate from `mcu/` and has no
external dependencies. Start in `mcu/` to select the firmware toolchain.
Build in the stand-in workspace so Cargo uses its Arm target and linker scripts.

```sh
toolchain=$(rustup show active-toolchain | cut -d ' ' -f1)
(cd ../sim/standin && cargo +"$toolchain" build --release --locked)
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --locked --release --test bootloader -- --skip application::
```

The [ELF loader](../stock-bootloader/image.rs) looks in
`sim/standin/target/thumbv7em-none-eabihf/release/` by default.
`AP3H_STANDIN_DIR` can point to another directory containing both ELFs.
The harness reads the loadable segments and adds the 3H slot header to
the application **in memory for simulation**. Unused flash reads as `0xFF`.

## What the simulation models

After startup the bootloader checks the mode flag. With a clear flag it
evaluates the primary and staging slots and can hand off to the application.
With an update request it opens a window of up to 100 `get_down` polls.
The receiver waits for USART1 transmission complete after the final EOT
acknowledgement. Resetting earlier can discard the byte even with valid
staging contents. A [regression test](../stock-bootloader/transfer.rs)
advances the simulator in 10 µs steps to observe that boundary. The
subsequent boot evaluates the staged image. This describes the substitute
loader only.

The application stand-in sends `get_down` every 200 ms. On an update offer
it sends a `result` line, erases sector 2, sets the flag to `0x01`, waits
200 ms and requests reset. The [stock application test](../stock-bootloader/transfer.rs)
observes the flag operation in isolation. The polling interval, reply
wording and reset delay are stand-in choices. The [Rust 3H application](../../docs/firmware/update-entry.md)
instead stops the fan command and stays silent after accepting the offer.
The sender offers the update again when the loader polls.

## Comparison with the captured loader

The [shared test harness](../stock-bootloader/main.rs) runs
[slot selection](../stock-bootloader/decision.rs),
[receiver](../stock-bootloader/transfer.rs) and
[power interruption](../stock-bootloader/interruption.rs) cases on both
loaders. Separate tests check the stand-in's timing, handoff and simulated
application.

When a private capture is available, the [comparison suite](../stock-bootloader/compare.rs) runs the same scenarios
on both loaders. It compares boot outcomes, serial output, the ordered flash
operations and the final flash bytes outside the loader. It normalises
the loader's `result` text and allows for the receiver timeout difference.
Set up the [private capture](../stock-bootloader/README.md#private-capture)
and replace `-- --skip application::` above with `-- --ignored compare::`.

## Known differences

| Aspect | Captured 3H loader in CortexSim | Stand-in |
| --- | --- | --- |
| Clock at handoff | HSE-derived PLL | Reset HSI |
| Startup | Configures additional PWR, SYSCFG, EXTI and DMA state. Sends three USART2 status lines. | Minimal peripheral setup, no USART2 status text |
| Poll spacing | 141 ms between transmitted polls in the clock model | 205 ms with instantaneous TX |
| Receiver wait | About 516.7 ms per timeout | 500 ms per timeout |
| Idle time | Polling | `wfi` lets the emulator advance to the next tick |
| Staging range | The length comparison extends beyond the physical staging region | Reads and writes stay within the 256 KiB staging region |

Both models leave the application on the loader's stack at entry. The
[handoff code](../../docs/firmware/handoff.md) must initialise its own stack and
restore the expected processor state. The comparisons establish observable
behaviour for tested cases only. They cannot establish actual oscillator
timing, physical flash behaviour during a power cut or operation of a
complete manufacturer application.
