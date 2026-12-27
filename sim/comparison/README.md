# Comparing controller behaviour with reference firmware

[run.sh](run.sh) compares eight purifier profiles and [six Smartmi fan and
humidifier revisions](#smartmi-fans-and-humidifier). It builds the candidate
from a reviewed checkout and verifies the full SHA-256 of each reference.
Each pair runs the same scenarios against independent expectations.

## Comparison matrix

[purifiers.txt](purifiers.txt) pins the controller,
board revision identifier, source region, four-digit version and file digest.
The 3H input is a private full-flash capture. The runner also uses this
verified file for the complete [loader suite](../stock-bootloader/README.md#3h-loader),
including interruption and recovery. The source region is recorded as
local. The other seven purifier inputs are application transfers for the German channel.

Each purifier pair receives the [same sequence](../stock-bootloader/startup/scenario.rs).
The [oracle](../stock-bootloader/startup/oracle.rs) checks identity, polling,
power, a 74 µg/m³ input, settled Auto command, an open contact and closure
without a restart. The differences in clock timing below are deliberate. They do not exempt a candidate from the zero-clock requirement.

| Model | Profile | Original entry | Candidate | Additional evidence outside this comparison |
| --- | --- | --- | --- | --- |
| 3H | mb3 | Captured loader | Packed image | [Slot selection, interrupted transfers and recovery](../stock-bootloader/README.md#3h-loader) |
| Elite | meb1 | Application | Packed image | [In-application receiver](../cortexsim/tests/update/receiver.rs) |
| 4 | mb5 | Application | Packed image | [Page mark and reset](../cortexsim/tests/update/page_mark.rs) |
| 4 Pro | vb4 | Application | Packed image, 0 Hz instead of 2 Hz at rest | [Page mark and reset](../cortexsim/tests/update/page_mark.rs) |
| Smartmi | za1 | Application | Packed image, 0 Hz instead of 2 Hz at rest | [Page mark and reset](../cortexsim/tests/update/page_mark.rs) |
| 3C | mb4 | Application | Simulation ELF | [Combined key and refusal of updates](../segmented/scenarios.rs) |
| 3C | mb4a | Application | Simulation ELF | [Separate mode key and refusal of updates](../segmented/scenarios.rs) |
| 4 Lite | rmb1 | Application | Simulation ELF | [Climate CRC, mode key and refusal of updates](../segmented/scenarios.rs) |

### Contact timing

Before the first ON request both images must have zero starts and a
zero clock. After opening the contact the harness samples the clock
every millisecond for 1.5 s and counts clock starts through the power
query. Every profile must first reach zero. The 4 Pro 0027 original
reaches zero at 955 ms and starts its 2 Hz idle signal at 958 ms.
Smartmi 0021 reaches zero at 87 ms and enters idle at 89 ms.
Each of those references must have exactly one such transition.

On 4 Lite 0058 the command changes from 279 Hz to 3 Hz through a brief
zero crossing in the first millisecond. CortexSim counts one new clock
start. The first 344 samples must all read 3 Hz. Sample 345 must read
zero. This is a transition before the sampled stop, distinct from
the two original idle signals above. It does not establish a mechanical
restart or an original defect.

The remaining references and every candidate must have zero starts in
this interval. A sample above the permitted idle rate after stopping
also fails the check. The exact
reference times in the [oracle](../stock-bootloader/startup/oracle.rs)
identify this input sequence and polling phase. They are reproducibility
checks for the pinned files. They do not measure worst-case latency,
rotor standstill or a physical safety limit.

All eight candidates must reach idle on the first sample, remain at
zero at the end of the opening and stay off after closure. The controller
deliberately stops driving immediately instead of waiting for the
original polling interval. The reference behaviour is recorded separately
from confirmed original defects. The test then requests a fresh start
and a normal stop on both sides.

The [packed OLED scenarios](../cortexsim/README.md) cover additional timing,
faults, persistence and gestures on the candidate. Their results are separate
from the paired observations. With application-only originals the actual loader,
partition boundaries and recovery after flash loss remain unverified. For F0,
[unresolved hardware and persistence questions](../segmented/README.md#limits)
preclude installation. Only [recorded unit runs](../../docs/UNITS.md) constitute
physical evidence for the specific images listed there.

## Smartmi fans and humidifier

The same job calls [smartmi.sh](smartmi.sh) with its private temporary
directory. The [six additional transfers](../f0/comparison/pins.tsv) use the
same provider and the full transfer digest for retrieval. The adapter verifies
the payload digest separately. Two fresh boots per revision exercise the
[radio oracles](../f0/comparison/README.md) on both sides. A candidate failure
stops this comparison before reference retrieval. A verified exception applies
only to its reference. Incomplete emulation returns code 2 for investigation.
A definite failure takes precedence over uncertainty in either family.

## Private inputs

On an isolated machine, set `OEM_REFERENCE_DIR` to an operator-managed,
read-only directory outside the checkout. For each pinned digest provide
one of the following files.

- `<digest>.bin` is an authorized local copy. This is the only supported
  source for the full 3H capture.
- `<digest>.url` contains a reviewed, credential-free HTTPS URL on
  Xiaomi's official distribution host. Use this only when both the right
  to use the file and the channel terms permit direct automated retrieval.
  [reference.sh](reference.sh) refuses other hosts, query strings and
  redirects. It never requests authentication. When access terms are
  unclear, use only a legitimately obtained private copy.

Prepare the Rust toolchain, both Arm targets, flip-link, OpenSSL and the
locked dependencies before mounting the private directory. Use an isolated
temporary volume for `TMPDIR`. From the repository root run

```sh
sim/comparison/run.sh
```

Each input is checked again inside the [test process](../stock-bootloader/startup/source.rs).
The harness reads the exact bytes it hashes. Temporary inputs and test
logs are removed on exit. Destroy the temporary volume at teardown even
if the runner is interrupted. Never put original files, memory or serial
dumps, keys, decompilations or credentials into source control, caches,
artifacts or published logs.

## Trusted automation

The [private workflow](../../.github/workflows/oem-comparison.yml) accepts
manual dispatch on protected main only. Restrict the organization runner
group `oem-reference` to this workflow at `refs/heads/main` in this
repository. Use an ephemeral Linux runner with label `ephemeral-linux`,
an isolated temporary disk and a pre-provisioned toolchain. Restrict network
egress to authorized services. Do not register a general-purpose runner
with access to the corpus. Never mount reference data on a pull-request
runner or execute untrusted changes with access to it.

Public jobs use synthetic inputs, candidate simulations and the comparison
rule tests. No private job should be counted as passed until it actually
ran on the reported commit. See the [outcomes and exception rules](../stock-bootloader/README.md).
A new deviation fails comparison. Only a narrowly reproduced original
failure can enter the [exception registry](../stock-bootloader/startup/exceptions.rs).
A corrected original makes the entry stale. The candidate must still
pass the independent expectation.

## Basis for observation

The project's interpretation of [Directive 2009/24/EC, Articles 5(3)
and 6](https://eur-lex.europa.eu/legal-content/RO/TXT/?uri=CELEX:32009L0024)
is that an authorized user may observe, study and test how a program
operates to understand its underlying ideas and principles during acts
the user is entitled to perform. Article 6 concerns interoperability only
under its particular conditions. CDN availability alone establishes no
license to obtain or distribute firmware. This comparison uses observable
behaviour. It grants no right to redistribute the programs.
