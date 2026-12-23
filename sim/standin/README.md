# 3H bootloader and application stand-ins

**Simulation only. Never flash or distribute these binaries as device firmware.**
These two Rust programs let the [3H end-to-end simulation](../../docs/END_TO_END_SIMULATION.md)
exercise updates without manufacturer binaries. They model the AC-M6-B01
only. Elite, 4, 4 Pro and Smartmi use [direct payload startup](../cortexsim/README.md)
in their own simulations.

| Image | Target region | Role |
| --- | --- | --- |
| [`boot-standin`](src/bin/boot.rs) | [Sectors 0–1](boot.x) at `0x08000000` | Boot decision, application handoff, update window and 128-byte XMODEM receiver |
| [`stock-app-standin`](src/bin/stock_app.rs) | [Primary application](app.x) at `0x0800C200` | Polls a serial peer and requests entry into the loader |

The [shared code](src/lib.rs) supplies the minimal timer, UART and flash
operations. The application has no fan, sensors or MIIO property map.
The programs implement the behaviour described in the
[3H bootloader reference](../../docs/STOCK_BOOTLOADER.md). They contain
no original manufacturer code or data.

## Local build and tests

This [Cargo workspace](Cargo.toml) is separate from `mcu/` and has no
external dependencies. Install the `thumbv7em-none-eabihf` target for
the active toolchain. With the [test environment](../stock-bootloader/README.md)
active, run from the repository root.

```sh
(cd sim/standin && cargo build --release --locked)
(cd sim/stock-bootloader && AP3H_EVIDENCE_SEARCH=0 python3 -m pytest -q -rs tests/test_standin.py)
```

The [ELF loader](../stock-bootloader/stockboot/standin.py) looks in
`sim/standin/target/thumbv7em-none-eabihf/release/` by default.
`AP3H_STANDIN_DIR` can point to another directory containing both ELFs.
The harness reads the loadable segments and adds the 3H slot header to
the application **in memory for simulation**. Unused flash reads as `0xFF`.

## What the simulation models

After startup the bootloader checks the mode flag. With a clear flag it
evaluates the primary and staging slots and can hand off to the application.
With an update request it opens a window of up to 100 `get_down` polls.
A completed transfer resets the machine. The subsequent boot evaluates
the staged image.

The application stand-in sends `get_down` every 200 ms. On an update offer
it sends a `result` line, erases sector 2, sets the flag to `0x01`, waits
200 ms and requests reset. The [stock application test](../stock-bootloader/tests/test_update_mode.py)
observes the flag operation in isolation. The polling interval, reply
wording and reset delay are stand-in choices. The [Rust 3H application](../../docs/UPDATE_ENTRY.md)
instead stops the fan command and stays silent after accepting the offer.
The sender offers the update again when the loader polls.

## Comparison with the captured loader

[`test_standin.py`](../stock-bootloader/tests/test_standin.py) reuses the
applicable [boot decision](../stock-bootloader/tests/test_boot_decision.py)
and [receiver](../stock-bootloader/tests/test_update_mode.py) test bodies,
including the primary/staging matrix and the interruption scenarios.
`STOCK_ONLY` lists exclusions that depend on the exact vendor code, clock
setup, debug text, captured slots or application. Separate tests check the
stand-in's timing, handoff and simulated application.

When a private capture is available, the harness runs the same scenarios
on both loaders. It compares boot outcomes, serial output, the ordered flash
operations and a digest of the final flash outside the loader. It normalises
the loader's `result` text and allows for the receiver timeout difference.
Without the capture, these direct comparisons skip.

## Known differences

| Aspect | Captured 3H loader in Unicorn | Stand-in |
| --- | --- | --- |
| Clock at handoff | HSE-derived PLL | Reset HSI |
| Startup | Configures additional PWR, SYSCFG, EXTI and DMA state. Sends three USART2 status lines. | Minimal peripheral setup, no USART2 status text |
| Poll spacing | About 105 ms of tick time plus a busy loop sized for 100 ms | 205 ms of tick time |
| Receiver wait | About 516.7 ms per timeout | 500 ms per timeout |
| Idle time | Polling | `wfi` lets the emulator advance to the next tick |
| Staging range | The length comparison extends beyond the physical staging region | Reads and writes stay within the 256 KiB staging region |

Both models leave the application on the loader's stack at entry. The
[handoff code](../../docs/HANDOFF.md) must initialise its own stack and
restore the expected processor state. The comparisons establish observable
behaviour for tested cases only. They cannot establish actual oscillator
timing, physical flash behaviour during a power cut or operation of a
complete manufacturer application.
