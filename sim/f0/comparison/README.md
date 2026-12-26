# Smartmi radio comparison

The [scenario table](scenarios.rs) fixes the commands and the expected replies
independently of either implementation. Each revision runs two scripts
from separate fresh boots. The first checks settings and their readback.
The second sweeps panel values or both sides of each speed threshold. Across
twelve boots the oracles cover 36 identity lines and 137 command replies.
A match does not establish parity outside the exercised trajectories.

## Evidence by revision

| Model | Reference | Region | Selector | Script | Observed boundary and remaining bench work |
| --- | --- | --- | --- | --- | --- |
| ca4 | 0017 | de | 1 | 11 + 7 numeric | GPIOC clock pre-enabled at reference entry. Check the real handoff, water sensor, software I²C devices, UART2, drying and cleaning. |
| za3 | 0013 | de | 2 | 12 + 13 named | Diagnostic boot. Confirm tach input, control outputs, protection thresholds and buttons. |
| za4 | 0013 | de | 8 | 12 + 13 named | BLE version 1234. Confirm battery, feedback and display hardware independently of za3. |
| za4 | 0014 | ru | 3 | 12 + 13 named | BLE version 0014. Recheck button and restart behavior on this revision. |
| za5 | 0018 | de | 9 | 10 + 12 numeric | Lock restore depends on the saved running state. Confirm retained state, actuator and battery protections. |
| za5 | 0024 | i2 | 4 | 10 + 12 numeric | Lock cleared on simulated restart. Confirm display, feedback, SHT timing and fault conditions. |

The [reference adapter](reference.rs) starts at the application vectors, with
no original loader. A cold GPIOC access on ca4 fails strict checking without
the stated clock assumption. Fan fixtures use erased, immediate-write I²C
memory. The ZA5 fixtures also supply a climate peer. The pinned emulator reports
unsupported fan register accesses including I²C target mode and timer registers.
[Peripheral diagnostics](gaps.rs) report public labels, access direction,
counts and first instruction counts. Unknown addresses are grouped as OTHER.
A strict fault limits the inference from that point onward. Matching radio
bytes after the fault remain `EMULATOR_UNCERTAIN`. Earlier failures still
take precedence. The summary distinguishes commands that received an answer,
commands delivered without a reply, and commands never sent.

The [candidate](../scenarios/main.rs) starts in the [reset harness](../BOOT.md)
and must pass every assertion with no strict errors. It starts off, never
energizes anything, treats missing measurements as unavailable and rejects bad
climate CRCs. It keeps every SET status that fits and rejects an unrepresentable
response as a whole. Some reference ZA5 batches answered only the first item.
The candidate deliberately preserves a trailing OFF. These differences are
outside the shared script and do not qualify for automatic exceptions.

## Public and private execution

Public pull requests build and run the candidate plus the reference adapter's
policy tests. They have no access to the private corpus. From `mcu/`, run

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test f0
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example smartmi-reference
```

The [shared runner](../../comparison/README.md) invokes both families. Its
[Smartmi step](../../comparison/smartmi.sh) runs the candidate before using
the same input provider as the purifiers. The reference adapter is a consumer
for a trusted private runner. It has no
network client. Use a reviewed, immutable checkout and build it separately from
credentialed retrieval. Never run untrusted pull request code with corpus access.
The trusted provider must match model, region, version and SHA-256 against
[pins.tsv](pins.tsv). Use an official authorized channel only after checking
the terms and the operator's entitlement. When rights are unclear or access
requires authentication, use only a lawfully acquired private copy. Public CDN
availability alone grants no unrestricted license. Do not bypass access controls.

The project reads [Directive 2009/24/EC, Article 5(3)](https://eur-lex.europa.eu/legal-content/RO/TXT/?uri=CELEX:32009L0024)
as permitting an authorized user to study, observe or test a program to
understand its underlying principles while performing acts they are entitled
to perform. Article 6 addresses interoperability only under its specific
conditions. Neither provision is treated here as authorization to distribute
firmware or to obtain a copy without permission.

Build the adapter on a trusted runner with OpenSSL on PATH. Invoke it once per
selector, supplying an authorized transfer or its verified payload on stdin.
For example, for the humidifier, with the working directory still at `mcu/`,

```sh
cargo build --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example smartmi-reference
../sim/cortexsim/target/release/examples/smartmi-reference 1 < "$AUTHORIZED_TRANSFER"
```

The adapter verifies the transfer digest before removing its four-byte trailer
and checks the payload digest before simulation. It prints only verdicts,
public identifiers, hashes and counts. In automation, set `SMARTMI_RESULT_FILE`
to an unused path on the private volume. Publish only that structured report.
Discard both process streams, including any diagnostics from dependencies.
Keep inputs in isolated, temporary
storage outside the checkout. Never put original files, extracts, memory,
credentials, raw traces or disassembly in logs, caches or artifacts. Do not
publish executables with embedded inputs.

## Interpreting a run

| Outcome | Meaning |
| --- | --- |
| PASS | The peer matched the fixed assertions with no strict errors. |
| CANDIDATE_REGRESSION | The candidate radio reply failed the independent assertion in the public suite. |
| OEM_EXPECTED_FAIL | A confirmed exception matched the exact pinned reference, scenario and response signature. |
| OEM_UNEXPECTED_FAIL | A new mismatch requires investigation. |
| EMULATOR_UNCERTAIN | At least one strict fault limits the inference. The summary distinguishes matching bytes from mismatches. |
| STALE_OEM_EXCEPTION | A registered failure now passes. Review and remove the obsolete exception. |

A candidate regression fails the public test independently. The captured
test output identifies the selector and last command under test. The candidate
never consults the [versioned exception list](verdict.rs), which starts empty.
A reference exception needs the exact pin, scenario, SHA-256 of the specific reply without
CR, reproduction, independent evidence and reason. A second SHA-256 binds the
announcements and every preceding command and oracle through that scenario.
A change to the setup, revision or signature invalidates the waiver. A matching
confirmed defect does not fail the candidate. A stale waiver or unknown failure produces exit
1. Uncertain references return 2 for separate investigation. A clean or
fully adjudicated reference returns 0. No blanket skip or allow-failure is
part of this adapter.
