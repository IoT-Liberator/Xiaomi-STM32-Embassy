# Boot and recovery on the 3H controller

Start here to follow the controller from power-on through slot selection,
an update over MIIO and XMODEM, or recovery after a failed start. This is
a Rust test target in the [CortexSim workspace](../cortexsim/Cargo.toml).
It uses the same pinned CPU and STM32F412 model as the [board scenarios](../cortexsim/README.md).
The [bootloader reference](../../docs/STOCK_BOOTLOADER.md) identifies the
observations that apply to the original AC-M6-B01.

## Choose a starting point

| Starting state | Execution | Evidence |
| --- | --- | --- |
| [Simulated handoff](../cortexsim/tests/handoff.rs) | The application starts with inherited peripheral state | Cleanup, interrupts and application behaviour |
| [Public stand-ins](../standin/README.md) | The CPU resets into a locally built loader and reads synthetic slots | Repeatable tests of the loader contract without a private image |
| [Captured loader](decision.rs) | Sectors 0 and 1 contain the unmodified loader supplied at test time | Slot decisions, receiver behaviour and comparison with the stand-in |
| [Packed application](application.rs) | The linked slot runs from its vectors or receives control from the captured loader | Stack, fault handling, boot records and update entry |

The manufacturer firmware is absent from the repository. No test connects
to a device. Each power cut affects a private in-memory flash image.

## Public tests

Run these commands from the repository root with the [MCU toolchain](../../mcu/rust-toolchain.toml)
and [Arm linker](../../docs/LOCAL_VALIDATION.md). Both sets of inputs are
required for the complete public run.

```sh
(cd mcu && XTASK_LOCKED=1 cargo xtask pack --board mb3)
(cd sim/standin && cargo build --release --locked)
(cd sim/cortexsim && cargo test --release --locked --test bootloader)
```

[CI](../../docs/CI.md) runs the application group with the packed image
and the other public tests with the stand-ins. Use `-- application::` or
`-- --skip application::` respectively after the test target to run one group.

## Private capture

To include comparisons against the original loader, supply an absolute
path to a 512 KiB 3H flash capture in `AP3H_STOCK_FLASH`. Keep it outside
the repository. From `sim/cortexsim` run the following command.

```sh
cargo test --release --locked --test bootloader -- --include-ignored
```

The default run reports these tests as ignored even when a file exists.
Selecting them requires a valid capture. An explicit missing input fails
the test. [Image selection](image.rs) tries the direct override first,
then `AP3H_EVIDENCE_DIR` with `analysis/v21-rollback/current-flash-read1.bin`
beneath it, then a local `.evidence/` bundle up to the repository root.
Set `AP3H_EVIDENCE_SEARCH=0` to disable the ancestor search.

| Override | Default from the repository root |
| --- | --- |
| `AP3H_PACKED_IMAGE` | `mcu/target/pack/app-3h.slot.bin` |
| `AP3H_PACKED_ELF` | `mcu/target/mb3/thumbv7em-none-eabihf/release/purifier` |
| `AP3H_STANDIN_DIR` | `sim/standin/target/thumbv7em-none-eabihf/release/` |

Most comparisons pair the captured loader with synthetic slots. The
original slot and original application update-entry cases use the entire
capture. The [privacy test](privacy.rs) compares selected source files and
documents with nontrivial 12-byte windows and hexadecimal runs in the local
image. It reports file names and offsets. These checks cover only those
representations and files.

## Read the scenarios

- [Boot decisions](decision.rs) cover both slots, lengths, checksum fields,
  repeated resets and the processor state at the handoff.
- [The peer](host.rs) supplies the host side of [the transfer](transfer.rs).
  Inspect its block numbers, retries and responses alongside [flash operations](machine.rs).
- [Interruption tests](interruption.rs) stop after selected erase or program
  operations. They examine the next boot with a fresh host.
- [Side-by-side tests](compare.rs) compare the serial exchange, ordered flash
  operations, reset sequence and final flash outside the bootloader sectors.
- [Packed slot](application/slot.rs), [handoff](application/handoff.rs),
  [attempt count](application/attempts.rs), [faults](application/faults.rs)
  and [update entry](application/update.rs) exercise linked instructions.
- [Model tests](models.rs) cover input selection, the reference CRC,
  programming and erasure, RAM retention and the shared scenario inventory.

## Limits of the evidence

CortexSim advances virtual clocks. The peer queues complete responses so the
stand-in can read them on successive ticks. The wire comparison observes
register writes without serialization delay. A comparison of timeouts must
use the same timing boundary. The 1 KiB STX case with the captured receiver
uses a [local model](observation/bus.rs) of three reserved USART1 offsets.
Its response is conditional on those values. Other scenarios keep the
standard peripheral model. The clock-switch failure case forces only the
clock source status bits.

The interruption scenarios restart from the bytes visible after each
selected operation. They do not predict the contents of a real cell
during loss of supply. Observing entry into a slot proves neither complete
application startup nor successful operation on a physical purifier.

The fault cases enter the selected handler directly with active timer
outputs. They check stop and reset order without simulating exception
stacking. The update cases locate the entry symbol in the ELF and verify
its bytes against the slot before execution.
