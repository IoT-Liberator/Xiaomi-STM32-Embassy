# Original firmware startup and 3H loader recovery

The [CortexSim workspace](../cortexsim/Cargo.toml) defines the test targets.
`stock` observes the same MIIO startup signals from original firmware on
all eight purifier profiles. `bootloader` examines the 3H loader's slot
selection, transfer and recovery in detail. Both use the same simulator
revision as the [Rust firmware scenarios](../cortexsim/README.md).

## Original firmware startup

[The startup test](../comparison/purifiers/main.rs) runs each selected image for 8 s of virtual
time with a simulated host. It requires zero resets and checks that the
expected `model` line, `mcu_version` with four decimal digits and a
`get_down` poll occur in that order. The test checks the version format
without requiring a particular revision. Earlier polls are allowed. The
4 Lite, for example, polls before announcing its model.

| Model | Private file variable | Starting point | Accesses permitted by `Profile::known_access` when the simulator reports an error |
| --- | --- | --- | --- |
| 3H | `PEMU_MB3_STOCK` | Full 512 KiB flash, including the loader | None |
| Elite | `PEMU_MEB1_STOCK` | Transfer, reset handler from the payload vector table | None |
| 4 | `PEMU_MB5_STOCK` | Transfer, reset handler from the payload vector table | Listed writes to the boot alias and timer registers |
| 4 Pro | `PEMU_VB4_STOCK` | Transfer, reset handler from the payload vector table | Listed writes to the boot alias, flash and timer registers |
| Smartmi | `PEMU_ZA1_STOCK` | Transfer, reset handler from the payload vector table | Listed timer register writes |
| 3C (mb4) | `PEMU_MB4_STOCK` | Transfer, payload vectors | Listed timer and I²C accesses |
| 3C (mb4a) | `PEMU_MB4A_STOCK` | Transfer, payload vectors | Listed timer and I²C accesses |
| 4 Lite | `PEMU_RMB1_STOCK` | Transfer, payload vectors | Listed timer, GPIO and I²C accesses |

Use only authorized local images outside the repository on a trusted machine.
Set the variables above to absolute paths. For startup alone, leave
`PEMU_COMPARE` and `PEMU_UART_CANDIDATE` unset. From `mcu/` run one case
or all eight. A missing input fails its selected case.

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test stock -- --ignored --exact mb3
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test stock -- --ignored --exact mb3 meb1 mb5 vb4 za1 mb4 mb4a rmb1
```

Use exact test names for startup. An unfiltered `--ignored` also selects
[component observations](../comparison/purifiers/observations.rs) that need
verified reference pins and includes cases for the unpinned `mb5a` assembly.

The tests are ignored unless selected. The harness checks the address
and direction of each reported access before clearing CortexSim's bounded
diagnostic buffer. A full buffer, an unknown access or a reset fails the
experiment. The candidate must have **no** reported accesses. The original
flash must still match the whole input on 3H, or the [transfer payload](../../docs/firmware/image-formats.md)
on the other boards. The seven transfer files contain no original loader.
Booting the payload alone provides no evidence of loader acceptance,
installation or recovery.

## Compare a reference and a candidate

Keep paths, files, raw test output, UART transcripts and diagnostic traces
private. Use the [trusted runner](../comparison/README.md#trusted-automation)
for filtered reports. The Rust harness has no network client. Never give
an untrusted build access to the images or credentials.

The [input reader](../comparison/purifiers/source.rs) expects the variables below for each
selected profile. Substitute its uppercase ID for `MB4`. Take the expected
digest from the approved manifest independently of the input file. OpenSSL
hashes the bytes used in the simulation. The harness checks the original
model and announced version.

| Variable | Value |
| --- | --- |
| `PEMU_MB4_STOCK` | Absolute path to the original input listed above |
| `PEMU_MB4_PACK` | Absolute path to the unsigned packed candidate. All eight profiles use `_PACK` |
| `PEMU_MB4_SHA256` | SHA-256 of the entire original file, 64 lowercase hex characters |
| `PEMU_MB4_VERSION` | Four digits announced by the original on MIIO |
| `PEMU_MB4_REGION` | Source region from the manifest |
| `PEMU_MB4_REVISION` | Board revision from the manifest |

From `mcu/`, run the public registry tests and pack the selected candidate.
For the private comparison below, set the other five variables above and
leave `PEMU_UART_CANDIDATE` unset. The [automated build](../comparison/build.sh)
uses the same path for each selector.

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test stock
cargo xtask pack --board mb4 --locked
PEMU_MB4_PACK="$PWD/target/pack/mb4.bin" PEMU_COMPARE=1 cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test stock -- --ignored --exact mb4
```

[One script](../comparison/purifiers/scenario.rs) drives both sides with an H44 particle
sensor at 74 µg/m³, a synthetic radio peer and the board model's initial
memory. On 3H the settings marker is valid and the wear counter is erased.
The [UART oracle](../comparison/purifiers/uart.rs) checks two separate runs per image,
with the peer answering `cloud` and `offline`. See the [contract and
deliberate differences](../comparison/README.md#factory-radio-over-uart). After startup
it requests power, waits 18 s, checks readback and samples the Auto clock.
It opens the filter compartment for 1.5 s before querying power, then
recloses it for 2 s and checks for unintended starts. The readings are
command signals in a model. They do not measure mechanical stopping time
or certify the independent motor protection deadline.

Each pair also exercises an explicit restart and normal stop. The oracle
checks the clock after the contact stop and after the normal ON and OFF
sequence against independent expectations. On 4 Pro 0027 and Smartmi 0021
the original idle command measures 2 Hz. The candidate must gate the clock
at 0 Hz. The report names this intentional difference.
It does not establish how a real motor driver responds to 2 Hz.

The two 3C revisions and 4 Lite run on CortexSim's STM32F030C8 model.
Their exact silicon and electrical behaviour still require a bench check.
For each transfer, CortexSim uses the stack pointer and reset address
in the program’s vector table.
[Motor comparisons](../comparison/purifiers/scenario/motor.rs) check Sleep
on both networks. The offline sweep continues through Favorite, loss of
feedback and a restart after a stall. No original loader is present in
these three references.

The [oracle](../comparison/purifiers/oracle.rs) evaluates each observation against the
[measured expectations for the product](../comparison/purifiers/profiles.rs).
The [comparison runner](../comparison/purifiers/main.rs) uses the independent
[board profile](../cortexsim/tests/harness/profile.rs) to select the full-flash
and slot loader for 3H hardware. Other boards use the product selector to
look up the CortexSim device. Every selector needs its own reference identity
and UART expectations, even when two products share a pin map.

A candidate failure always fails the comparison. A new original failure,
an uncertain simulator result or a stale exception also fails it.
A confirmed original defect may yield `OEM_EXPECTED_FAIL` only when
the [registry](../comparison/purifiers/exceptions.rs) matches the profile, board revision,
region, firmware version, file digest, network state, scenario, expected value and actual
value. Include a reproducible procedure, evidence and reason with every
entry. A passing result on the same board revision and region flags an
obsolete entry for review, including after a version change.

## 3H loader

The [bootloader reference](../../docs/firmware/bootloaders.md) identifies the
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
linker](../../docs/validation/README.md). The stand-ins have their own
Cargo target and linker configuration.

```sh
cargo xtask pack --board mb3 --locked
toolchain=$(rustup show active-toolchain | cut -d ' ' -f1)
(cd ../sim/standin && cargo +"$toolchain" build --release --locked)
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test bootloader
```

[CI](../../docs/development/ci.md) runs the application group with the packed image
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
Selecting them requires a valid capture. Without `AP3H_STOCK_FLASH`, or with a
file of another length, they fail. The other inputs have defaults.

| Override | Default from the repository root |
| --- | --- |
| `AP3H_PACKED_IMAGE` | `mcu/target/pack/mb3.bin` |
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
- [Model tests](models.rs) cover the reference CRC,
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
