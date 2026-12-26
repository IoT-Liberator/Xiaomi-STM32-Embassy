# Original firmware startup and 3H loader recovery

The [CortexSim workspace](../cortexsim/Cargo.toml) defines two test targets.
`stock` observes the same MIIO startup signals from original firmware on
each supported controller. `bootloader` examines the 3H loader's slot
selection, transfer and recovery in detail. Both use the same simulator
revision as the [Rust firmware scenarios](../cortexsim/README.md).

## Original firmware startup

[The startup test](startup.rs) runs each selected image for 8 s of virtual
time with a simulated host. It requires zero resets and checks that the
expected `model` line, `mcu_version` with four decimal digits and a
`get_down` poll occur in that order. The test checks the version format
without requiring a particular revision.

| Model | Private file variable | Starting point | Accesses permitted by `check_accesses` when the simulator reports an error |
| --- | --- | --- | --- |
| 3H | `PEMU_MB3_STOCK` | Full 512 KiB flash, including the loader | None |
| Elite | `PEMU_MEB1_STOCK` | Transfer, reset handler from the payload vector table | None |
| 4 | `PEMU_MB5_STOCK` | Transfer, reset handler from the payload vector table | Listed writes to the boot alias and timer registers |
| 4 Pro | `PEMU_VB4_STOCK` | Transfer, reset handler from the payload vector table | Listed writes to the boot alias, flash and timer registers |
| Smartmi | `PEMU_ZA1_STOCK` | Transfer, reset handler from the payload vector table | Listed timer register writes |

Use absolute paths to local images outside the repository. From `mcu/`
run one case or all five. A missing input fails its selected case.

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test stock -- --ignored mb3
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test stock -- --ignored
```

These cases are ignored by default. They collect model errors throughout
the run. Of the accesses flagged by the simulator, only the listed writes
are accepted.
After the run the test compares flash with the entire input on 3H
and with the loaded [transfer payload](../../docs/IMAGE_FORMAT.md)
on the other boards. The exceptions belong only to
this original firmware test. The four transfer files contain no loader,
so they give no evidence of loader acceptance, installation or recovery.

## 3H loader

The [bootloader reference](../../docs/STOCK_BOOTLOADER.md) identifies the
observations that apply to the original AC-M6-B01.

### Choose a starting point

| Starting state | Execution | Evidence |
| --- | --- | --- |
| [Simulated handoff](../cortexsim/tests/handoff.rs) | The application starts with inherited peripheral state | Cleanup, interrupts and application behaviour |
| [Public stand-ins](../standin/README.md) | The CPU resets into a locally built loader and reads synthetic slots | Repeatable tests of the loader contract without a private image |
| [Captured loader](decision.rs) | Sectors 0 and 1 contain the unmodified loader supplied at test time | Slot decisions, receiver behaviour and comparison with the stand-in |
| [Packed application](application.rs) | The linked slot runs from its vectors or receives control from the captured loader | Stack, fault handling, boot records and update entry |

The manufacturer firmware is absent from the repository. No test connects
to a device. Each power cut affects a private in-memory flash image.

## Public tests

From `mcu/`, build the 3H slot and [the two stand-ins](../standin/README.md#local-build-and-tests)
before running the complete public suite. Use the [firmware toolchain and
linker](../../docs/LOCAL_VALIDATION.md). The stand-ins have their own
Cargo target and linker configuration.

```sh
cargo xtask pack --board mb3 --locked
toolchain=$(rustup show active-toolchain | cut -d ' ' -f1)
(cd ../sim/standin && cargo +"$toolchain" build --release --locked)
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test bootloader
```

[CI](../../docs/CI.md) runs the application group with the packed image
and the other public tests with the stand-ins. Use `-- application::` or
`-- --skip application::` respectively after the test target to run one group.

## Private capture

To include comparisons against the original loader, supply an absolute
path to a 512 KiB 3H flash capture in `AP3H_STOCK_FLASH`. Keep it outside
the repository. This variable belongs to `bootloader`. The independent
`stock` test uses `PEMU_MB3_STOCK`. From `mcu/`, after preparing the public
inputs, run the following command.

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test bootloader -- --include-ignored
```

The default bootloader run reports private tests as ignored even when a file exists.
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
