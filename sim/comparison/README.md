# Comparing controller behaviour with reference firmware

[run.sh](run.sh) compares eight purifier profiles and [six Smartmi fan and
humidifier revisions](#smartmi-fans-and-humidifier). It builds the candidate
from a reviewed checkout and verifies the full SHA-256 of each reference.
Each pair runs the same scenarios against independent expectations.

## Purifier reference pins

[purifiers.txt](purifiers.txt) pins the controller,
board revision identifier, source region, four-digit version and file digest.
The 3H input is a private full-flash capture. The runner also uses this
verified file for the complete [loader suite](../stock-bootloader/README.md#3h-loader),
including interruption and recovery. The source region is recorded as
local. The other seven purifier inputs are application transfers for the German channel.

## Factory radio over UART

[Public CI](../../.github/workflows/cortexsim.yml) builds each candidate and
runs the [same UART checks](../stock-bootloader/startup/uart.rs) as the
private comparison. Run `sim/comparison/candidate.sh mb3 meb1 mb5 vb4 za1 mb4 mb4a rmb1`
to reproduce this part without private inputs. The private run also boots
each pinned original. Each side must satisfy the independently recorded
expectations. No reference file is needed to evaluate a pull request.

Every profile gets two fresh boots. The simulated radio answers `net` with
`cloud` or `offline`, provides a synthetic address and has no valid clock.
The country reply is bare `EU` on mb4a and prefixed `country_code EU` on the
other profiles that ask. Neither scenario contacts Xiaomi. The test
does not determine which messages the real ESP32 forwards to a server.

| Profile | Extra radio queries | Offline reports | Contact sequence when reporting | Additional GETs after OFF |
| --- | --- | --- | --- | --- |
| mb3 | `time posix` online | Yes | 9:2 then OFF | Filter life, hours and limit, speed table, Favorite and temperature unit |
| meb1 | MAC, country | No | OFF then 9:4 | 9:10–11, Favorite |
| mb5, vb4 | MAC | Yes | 9:3 then OFF | 9:2, 9:5, 9:11, 14:1 |
| za1 | Country | No | 9:2 then OFF | Favorite, 13:5, 13:7, 15:8–9 |
| mb4, mb4a | MAC, bare `time`, country on mb4a | Yes | OFF then 9:3 | Filter life and hours, RPM, countdown |
| rmb1 | Country | No | 9:3 then OFF | Filter life, hours and days, RPM, country, countdown |

The oracle checks identity order and BLE product, polling, successful SET
and GET responses, PM notification, power transitions, contact events and
offline silence where applicable. It rejects duplicate openings, early ON,
unexpected commands and unsolicited service 91. A negotiated host keeps
[its extensions](../../docs/MIIO_EXTENSIONS.md), including ESP32 update
progress.

### Report grouping and cadence

The [factory expectations](../stock-bootloader/startup/profiles.rs) select the
poll cadence, radio queries and packet sequences by product. The independent
[packet plans](../stock-bootloader/startup/uart/timing.rs) name every packet
and its ordered service/property pairs for each phase.
Both images must send exactly these packets. An extra retry, missing refresh,
split snapshot or reordered field fails even when every final GET is correct.

| Product | Profile | Offline reports | Cloud reports | Quiet poll interval (ms) |
| --- | --- | ---: | ---: | --- |
| 3H | mb3 | 13 | 14 | 180 |
| Elite | meb1 | 0 | 6 | 200 off, about 216 on |
| 4 | mb5 | 17 | 18 | 140 |
| 4 Pro | vb4 | 27 | 31 | 140 |
| Smartmi | za1 | 0 | 9 | 400 |
| 3C | mb4 | 5 | 7 | 160 |
| 3C | mb4a | 5 | 7 | 200 |
| 4 Lite | rmb1 | 0 | 8 | 200–220 typical |

The [timing check](../stock-bootloader/startup/uart/reports.rs) measures
from boot for initialization and from the command response or contact edge
for the other reports. The radio samples every 20 ms. A measured interval
can shift by one sample when its endpoints round in opposite directions.
The safety stop may publish earlier than the original. It must still meet
the deadline and preserve packet order. Within a burst the check also
bounds the time between packets so that two individually valid deadlines
cannot collapse into one transmission. The motor interlock has its own
stricter check.

The [poll check](../stock-bootloader/startup/uart/polls.rs) compares consecutive
uninterrupted polls before and during operation. The total number of polls
also depends on initialization, command latency, competing UART traffic and
the duration of the final readback. It is recorded separately.

#### What triggers repeated reports

Additional private runs varied startup delay, particulate input and the
interval between power transitions. On 4 and 4 Pro, a normal restart
without opening the compartment omitted the filter refresh. The next
start after filter access included it. On Smartmi, sampling the changing
gas index produced no separate gas frames during these runs.

Of 20 additional 4 Lite starts, four repeated the filter group 240 ms
later. Their first transmission followed a command poll by 0–20 ms.
The other 16 starts had a gap of at least 100 ms and a single group.
In the pinned restart after contact closure the gap was 60 ms, followed
by two groups 240 ms apart.
The simulation candidate revalidates the filter after a downlink following
contact access. It waits for acknowledgement between the two frames.
This reproduces the observed overlap behaviour in the paired test. The
OEM's internal trigger and unobserved timing phases remain unknown.

This scenario fixes the simulated input at PM2.5 = 74. The oracle checks
selected values including the settled PM reading and power states. Live
readings during sensor warm-up, numeric padding, firmware version, retained
settings, other network states and byte-for-byte UART equality remain outside
the claim. In particular a candidate may have a fresh sensor reading while
the original is still sending its startup value.

### Automatic MCU update remains disabled

Only mb5 0023, vb4 0027 and rmb1 0058 emit `set_mcu_auto_ota on` with the
acknowledging test peer. The candidate must emit **zero** automatic update
configuration commands on every profile. No command was sent to a device.

In separate eight-second simulator trials with a 5 ms peer and no positive
acknowledgement, the 4 and 4 Pro repeated the request and requested reboot.
The 4 Lite continued after three requests. Results varied with peer timing
on the 4. The command can reach a configuration write in the original
4 and 4 Pro radio software. Persistence, download, offer and installation
effects, and the 4 Lite radio implementation remain unverified. Keep this
separate from displaying progress and from user-requested MCU transfers.

## Comparison matrix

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
| 3C | mb4 | Application | Simulation ELF | [Combined key and refusal of updates](../cortexsim/tests/segmented.rs) |
| 3C | mb4a | Application | Simulation ELF | [Separate mode key and refusal of updates](../cortexsim/tests/segmented.rs) |
| 4 Lite | rmb1 | Application | Simulation ELF | [Climate CRC, mode key and refusal of updates](../cortexsim/tests/segmented.rs) |

### Auto target

At 74 µg/m³ the original follows its own speed policy and the candidate
uses [the default continuous curve](../../docs/AUTO_CURVE.md). The
[profile expectations](../stock-bootloader/startup/profiles.rs) pin both
timer frequencies independently. The log identifies the intentional difference
as `AutoClockHz`. A mismatch on either side fails comparison. The input,
readback, observation time, UART schedule and interlock checks still apply.

### Contact timing

Before the first ON request both images must have zero starts and a
zero clock. After opening the contact the harness samples the clock
every millisecond for 1.5 s and counts clock starts through the power
query. Every profile must first reach zero. The 4 Pro 0027 original
reaches zero at 955 ms offline and starts its 2 Hz idle signal at 958 ms.
Online those samples are 891 and 894 ms. Smartmi 0021 reaches zero at
87 ms and enters idle at 89 ms offline, or 97 and 98 ms online.
Each of those references must have exactly one such transition.

On 4 Lite 0058 the command changes from 279 Hz to 3 Hz through a brief
zero crossing in the first millisecond offline or the second online. CortexSim counts one new clock
start. Offline samples 1–344 must read 3 Hz and sample 345 must read zero.
Online sample 1 retains 279 Hz, samples 2–346 must read 3 Hz and sample
347 must read zero. This is a transition before the sampled stop, distinct from
the two original idle signals above. It does not establish a mechanical
restart or an original defect.

The remaining references and every candidate must have zero starts in
this interval. A sample above the permitted idle rate after stopping
also fails the check. The exact
reference times in the [factory expectations](../stock-bootloader/startup/profiles.rs)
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
partition boundaries and recovery after flash loss remain unverified. For STM32F0,
[unresolved hardware and persistence questions](../cortexsim/firmware/segmented/README.md#limits)
preclude installation. Only [recorded unit runs](../../docs/UNITS.md) constitute
physical evidence for the specific images listed there.

## Smartmi fans and humidifier

The same job calls [smartmi.sh](smartmi.sh) with its private temporary
directory. The [six additional transfers](smartmi/pins.tsv) use the
same provider and the full transfer digest for retrieval. The adapter verifies
the payload digest separately. Two fresh boots per revision exercise the
[radio oracles](smartmi/README.md) on both sides. A candidate failure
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
failure for one network state can enter the [exception registry](../stock-bootloader/startup/exceptions.rs).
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
