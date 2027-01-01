# Smartmi radio comparison

The [scenario table](scenarios.rs) fixes the commands and the expected replies
independently of either implementation. Each script starts from a fresh boot.
The first two check settings and boundary values. All fans also run without
EEPROM. The climate scripts wait for a complete SHT3x transfer before sending
the first query. Together the 30 boots exercise 90 identity lines and 407
command replies. See the [exploratory comparisons](differences.md) for the
separate investigation of 112 historical rows.

## Evidence by revision

| Model | Reference | Region | Selector | Script | Observed boundary and remaining bench work |
| --- | --- | --- | --- | --- | --- |
| ca4 | 0017 | de | 1 | 12 + 7 + 7 + 2 + 1 + 1 numeric | GPIOC clock pre-enabled at reference entry. Check the real handoff, water sensor, software I²C devices, UART2, drying and cleaning. |
| za3 | 0013 | de | 2 | 12 + 13 + 5 + 65 named | Diagnostic boot. Confirm tach input, control outputs, protection thresholds and buttons. |
| za4 | 0013 | de | 8 | 12 + 13 + 5 + 65 named | BLE version 1234. Confirm battery, feedback and display hardware independently of za3. |
| za4 | 0014 | ru | 3 | 12 + 13 + 5 + 65 named | BLE version 0014. Recheck button and restart behavior on this revision. |
| za5 | 0018 | de | 9 | 10 + 12 + 5 + 2 + 4 + 13 numeric | The reference can resume a saved running state. The candidate [restores the lock](../../cortexsim/tests/fan_humidifier/storage.rs) but stays off. Confirm retained state, actuator and battery protections. |
| za5 | 0024 | i2 | 4 | 10 + 12 + 5 + 2 + 4 + 13 numeric | The reference restarted off. The candidate clears the lock and stays off. Confirm display, feedback, SHT timing and fault conditions. |

The [reference adapter](reference.rs) starts at the application vectors, with
no original loader. A cold GPIOC access on ca4 fails strict checking without
the stated clock assumption. Fan fixtures start with erased, immediate-write I²C
memory or with no device at the storage address. The latter is a cold boot
condition. Unplugging a live store has separate [candidate tests](../../cortexsim/tests/fan_humidifier/storage.rs).

The [GPIO peer](ca4_bus.rs) watches PB10/PB11 edges for CA4. It implements
one peer per boot. The climate scripts use an immediately ready SHT3x at
address 0x44. A complete read requires
all six bytes, the final NACK and STOP. The ZA5 peer uses I2C2 and a
different sample from the startup placeholders. Both implementations
receive the same synthetic frame for a given test. The candidate must
also pass CRC and recovery tests on its own. The reference peer retains the
exact precomputed six bytes, the single command `24 00` and the
full-read-at-STOP barrier. CortexSim SHT3x generates its frame from
rounded temperature and humidity inputs and models conversion timing.
It serves the component, while the reference peer holds the independent
input and completion rule of this comparison.

The CA4 preference script instead selects a [memory peer](eeprom.rs) at
0x50 with a two-byte, high-byte-first pointer. A uniform fill of 0x01
induces initialization in the simulated reference. Only a STOP ending a
data write makes the script ready. The candidate starts with no valid
journal. Readbacks check the initial preferences and an explicit OFF
without inferring the original record layout or physical page timing. The same memory peer serves
the hardware I²C endpoint and CA4's GPIO transactions. Its full 16-bit
pointer, immediate writes, linear wrap and STOP observation are fixture
semantics. The CortexSim Ee24 commits page writes at STOP and models a
programming interval. Substituting it would change these scenarios.

The sustained ZA3/ZA4 script locks the panel, requests power, sets and
reads 30 percentages, then checks the running state and shutdown. A synthetic
PA3 transition every 10 ms starts at 2.2 s. The locked stop input is asserted
for 80 ms every 4.2 s starting at 3.4 s. The reference receives the level
on PA4. The candidate receives a decoded level and checks each rising edge
through TIM15. The reference uses time since application entry. The candidate
starts the signal schedule after its handshake and timer setup, with requests
spaced 260 ms apart. Both peers see four complete pulses. These are controlled
inputs with no inferred physical polarity or trip threshold.

The ZA5 scripts issue ON and OFF separately, exercise lock and brightness
while stopped, read back swing angle and cancel a running countdown.
An unsolicited `restore` between transactions receives a simulated
acknowledgement so the next command can run. It remains a separate failure
or uncertainty at the time observed. It never satisfies a command or
performs a real reset. The candidate must also honor OFF at the end of a batch.
The CA4 script reads the idle clock and the two revision-specific fields
together after a sequence of settings changes.

The pinned emulator models target address configuration and sub-second
RTC alarms. The remaining fan diagnostics in the fixed scripts concern five reserved
words on the STM32F030x8 model. [Peripheral diagnostics](gaps.rs) report public
labels, access direction, counts and first instruction counts. Unknown
addresses are grouped as OTHER. An unmapped timer address stays in OTHER.

## Timer sensitivity

The [controls](timers.rs) replay each fan script that recorded strict
diagnostics. The three common read patterns (zero, bit zero and all ones)
are compared with the strict boot. A second set changes a single word
relative to the zero run. A reported `exercised=false` means the override
served no clocked, aligned word read at the requested address. Reads at
other words cannot count toward it.

| Target | Value in isolation | Question |
| --- | ---: | --- |
| TIM6 + 0x08, TIM14 + 0x08 | 6 | Does the application skip a software counter start when the low three bits are 110? |
| TIM14 + 0x04, TIM16 + 0x08, TIM17 + 0x08 | 128 | Does the application copy bit seven or clear it before a write? |

Reports compare the complete transmitted USART1 byte sequence, including an
unfinished line, and the ordered fan EEPROM transactions, including pointer
bytes and repeated STARTs. Each control reports counts, equality flags and
maximum absolute time differences in simulated nanoseconds for transmitted
bytes and I²C events. Clocked timer starts count CR1 writes raising CEN. Equal
byte streams alone cannot establish equal timer activity. A missing or
incomparable time series reports `unavailable`. Strict stops resume within the
current poll interval so a diagnostic does not restart the radio clock.
Nonzero writes remain strict in all modes. No control can grant a pass.

A strict fault or a suspended USART1 frame limits the inference from that
point onward. The adapter compares the cycle of the line terminator with
the first diagnostic. A later event in the same sampling interval cannot
hide an earlier mismatch. A completed byte on a falling clock edge precedes
the pause. Mid-frame interruptions are reported separately from strict errors. Matching radio
bytes after the fault remain `EMULATOR_UNCERTAIN`. Earlier failures still
take precedence. The summary distinguishes commands that received an answer,
commands delivered without a reply, and commands never sent.

The [candidate](../../cortexsim/tests/fan_humidifier/main.rs) starts in the [reset harness](../../cortexsim/firmware/fan_humidifier/BOOT.md)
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
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test fan_humidifier
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example smartmi-reference
```

The [shared runner](../README.md) covers all three appliance
families. Its [Smartmi step](../smartmi.sh) runs the candidate
before requesting the six [pinned inputs](pins.tsv) from the same provider
as the purifiers. The reference adapter has no network client. Follow the
[private input rules](../README.md#private-inputs) and the
[project interpretation of Articles 5(3) and 6](../README.md#basis-for-observation).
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
| CANDIDATE_FAIL | The [runner](../smartmi.sh) could not confirm one passing candidate test against the shared radio expectations. |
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
