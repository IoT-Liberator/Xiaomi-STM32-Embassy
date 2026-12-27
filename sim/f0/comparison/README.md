# Smartmi radio comparison

The [scenario table](scenarios.rs) fixes the commands and the expected replies
independently of either implementation. Each script starts from a fresh boot.
The first two check settings and boundary values. All fans also run without
EEPROM. The climate scripts wait for a complete SHT3x transfer before sending
the first query. Together the 27 boots exercise 81 identity lines and 374
command replies. See the [exploratory comparisons](differences.md) for the
separate investigation of 112 historical rows.

## Evidence by revision

| Model | Reference | Region | Selector | Script | Observed boundary and remaining bench work |
| --- | --- | --- | --- | --- | --- |
| ca4 | 0017 | de | 1 | 12 + 7 + 2 + 1 + 1 numeric | GPIOC clock pre-enabled at reference entry. Check the real handoff, water sensor, software I²C devices, UART2, drying and cleaning. |
| za3 | 0013 | de | 2 | 12 + 13 + 5 + 65 named | Diagnostic boot. Confirm tach input, control outputs, protection thresholds and buttons. |
| za4 | 0013 | de | 8 | 12 + 13 + 5 + 65 named | BLE version 1234. Confirm battery, feedback and display hardware independently of za3. |
| za4 | 0014 | ru | 3 | 12 + 13 + 5 + 65 named | BLE version 0014. Recheck button and restart behavior on this revision. |
| za5 | 0018 | de | 9 | 10 + 12 + 5 + 2 + 4 numeric | Lock restore depends on the saved running state. Confirm retained state, actuator and battery protections. |
| za5 | 0024 | i2 | 4 | 10 + 12 + 5 + 2 + 4 numeric | Lock cleared on simulated restart. Confirm display, feedback, SHT timing and fault conditions. |

The [reference adapter](reference.rs) starts at the application vectors, with
no original loader. A cold GPIOC access on ca4 fails strict checking without
the stated clock assumption. Fan fixtures start with erased, immediate-write I²C
memory or with no device at the storage address. The latter is a cold boot
condition. Unplugging a live store has separate [candidate tests](../scenarios/storage.rs).

The [GPIO peer](ca4_bus.rs) watches PB10/PB11 edges for CA4. It implements
an ideal immediately ready SHT3x at address 0x44. A complete read requires
all six bytes, the final NACK and STOP. The ZA5 peer uses I2C2 and a
different sample from the startup placeholders. Both implementations
receive the same synthetic frame for a given test. The candidate must
also pass CRC and recovery tests on its own.

The sustained ZA3/ZA4 script locks the panel, requests power, sets and
reads 30 percentages, then checks the running state and shutdown. A synthetic
PA3 transition every 10 ms starts at 2.2 s. The locked stop input is asserted
for 80 ms every 4.2 s starting at 3.4 s. The reference receives the level
on PA4. The candidate receives a decoded level and checks each rising edge
through TIM15. The reference uses time since application entry. The candidate
starts the signal schedule after its handshake and timer setup, with requests
spaced 260 ms apart. Both peers see four complete pulses. These are controlled
inputs with no inferred physical polarity or trip threshold.

The ZA5 script issues ON and OFF separately. The candidate must also honor
OFF at the end of a batch. The CA4 script reads the idle clock and the two
revision-specific fields together after a sequence of settings changes.

The pinned emulator models target address configuration and sub-second
RTC alarms. The remaining fan diagnostics in the fixed scripts concern five reserved
words on the F030x8 model. [Peripheral diagnostics](gaps.rs) report public
labels, access direction, counts and first instruction counts. Unknown
addresses are grouped as OTHER. For a fan boot with strict diagnostics,
the adapter repeats the script using zero, bit 0 and all ones as experimental
read values. Each run reports its access counts, residual strict errors and
whether the ordered UART lines and completion state matched the strict boot.
The controls cannot grant a pass. Nonzero writes remain strict in all modes.

A strict fault or a suspended USART1 frame limits the inference from that
point onward. The adapter compares the cycle of the line terminator with
the first diagnostic. A later event in the same sampling interval cannot
hide an earlier mismatch. A completed byte on a falling clock edge precedes
the pause. Mid-frame interruptions are reported separately from strict errors. Matching radio
bytes after the fault remain `EMULATOR_UNCERTAIN`. Earlier failures still
take precedence. The summary distinguishes commands that received an answer,
commands delivered without a reply, and commands never sent.

The [candidate](../scenarios/main.rs) starts in the [reset harness](../BOOT.md)
and must pass every assertion with no strict errors. It starts off, never
energizes anything, treats missing measurements as unavailable and rejects bad
climate CRCs. It keeps every SET status that fits and rejects an unrepresentable
response as a whole. Some ZA5 reference batches produced a single status
and sometimes rejected even the first item.
The candidate deliberately preserves a trailing OFF. These differences are
outside the shared script and do not qualify for automatic exceptions.

## Public and private execution

Public pull requests build and run the candidate plus the reference adapter's
policy tests. They have no access to the private corpus. From `mcu/`, run

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test f0
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example smartmi-reference
```

The [shared runner](../../comparison/README.md) covers all three appliance
families. Its [Smartmi step](../../comparison/smartmi.sh) runs the candidate
before requesting the six [pinned inputs](pins.tsv) from the same provider
as the purifiers. The reference adapter has no network client. Follow the
[private input rules](../../comparison/README.md#private-inputs) and the
[project interpretation of Articles 5(3) and 6](../../comparison/README.md#basis-for-observation).
Never run untrusted pull request code with corpus access.

Build the adapter on a trusted runner with OpenSSL on PATH. Invoke it once per
selector, supplying an authorized transfer or its verified payload on stdin.
From `mcu/`, the humidifier uses selector 1.

```sh
cargo build --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example smartmi-reference
../sim/cortexsim/target/release/examples/smartmi-reference 1 < "$AUTHORIZED_TRANSFER"
```

The adapter verifies the transfer digest before removing its four-byte trailer
and checks the payload digest before simulation. It prints only verdicts,
public identifiers, hashes and counts. In automation, set `SMARTMI_RESULT_FILE`
to an unused path on the private volume. Publish only that structured report.
Discard both process streams, including any diagnostics from dependencies.
Keep inputs in isolated, temporary storage outside the checkout. Never put original files, extracts, memory,
credentials, raw traces or disassembly in logs, caches or artifacts. Do not
publish executables with embedded inputs.

## Interpreting a run

| Outcome | Meaning |
| --- | --- |
| PASS | The peer matched the fixed assertions before any strict fault or frame interruption. |
| CANDIDATE_REGRESSION | The candidate radio reply failed the independent assertion in the public suite. |
| OEM_EXPECTED_FAIL | A confirmed exception matched the exact pinned reference, scenario and response signature. |
| OEM_UNEXPECTED_FAIL | A new mismatch requires investigation. |
| EMULATOR_UNCERTAIN | A strict fault or interrupted frame limits the inference. The summary distinguishes matching bytes from mismatches. |
| STALE_OEM_EXCEPTION | A registered failure now passes. Review and remove the obsolete exception. |

A candidate regression fails the public test independently. The captured
test output identifies the selector and last command under test. The candidate
never consults the [versioned exception list](verdict.rs), which starts empty.
A reference exception needs the exact pin, scenario, SHA-256 of the specific reply without
CR, reproduction, independent evidence and reason. A second SHA-256 binds the
fixture, sensor frame where applicable, announcements and every command and oracle through that scenario.
A change to the setup, revision or signature invalidates the waiver. A matching
confirmed defect does not fail the candidate. A stale waiver or unknown failure produces exit
1. Uncertain references return 2 for separate investigation. A clean or
fully adjudicated reference returns 0. No blanket skip or allow-failure is
part of this adapter.
