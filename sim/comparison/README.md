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

## Factory component observations

The [reference-only tests](purifiers/observations.rs) run on the same
verified input as the comparison. The four full-flash 3H tests cover
loader startup, sensor DMA, watchdog and RTC, and filter access. Seven
transfer profiles each exercise startup with attached devices, contacts
and keys. The assemblies preserve the independent wiring expectations,
known peripheral limitations and per-board stimulus timing. These checks
describe factory behavior separately from the paired UART scenarios.

The trusted runner prints one count per profile and discards private
diagnostics. It requires the complete case count. Three further cases
for the STM32F412 variant of the 4 (`mb5a`) are registered separately.
They have no authorized input in the manifest and contribute no passes.

## Factory radio over UART

[Public CI](../../.github/workflows/cortexsim.yml) builds each candidate and
runs the [same UART checks](purifiers/uart.rs) as the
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
| mb4, mb4a | MAC, bare `time`, country on mb4a | Yes | OFF then 9:3 | Filter life and hours, countdown, coasting RPM |
| rmb1 | Country | No | 9:3 then OFF | Filter life, days used and days left, country, countdown, coasting RPM |

The oracle checks identity order and BLE product, polling, successful SET
and GET responses, PM notification, power transitions, contact events and
offline silence where applicable. It rejects duplicate openings, early ON,
unexpected commands and unsolicited service 91. A negotiated host keeps
[its extensions](../../docs/protocols/service-91/README.md), including ESP32 update
progress.

### Report grouping and cadence

The [factory expectations](purifiers/profiles.rs) select the
poll cadence, radio queries and packet sequences by product. The independent
[packet plans](purifiers/uart/timing.rs) name every packet
and its ordered service/property pairs for each phase.
Both images must send exactly these packets. An extra retry, missing refresh,
split snapshot or reordered field fails even when every final GET is correct.

| Product | Profile | Offline reports | Cloud reports | Quiet poll interval (ms) |
| --- | --- | ---: | ---: | --- |
| 3H | mb3 | 13 | 14 | 180 |
| Elite | meb1 | 0 | 6 | 200 off, 200–240 on with median 220 |
| 4 | mb5 | 17 | 18 | 140 |
| 4 Pro | vb4 | 27 | 31 | 140 |
| Smartmi | za1 | 0 | 9 | 400 |
| 3C | mb4 | 5 | 7 | 160 |
| 3C | mb4a | 5 | 7 | 200 |
| 4 Lite | rmb1 | 0 | 8 | 200–220 off, 200–280 on, both with median 220 |

The [timing check](purifiers/uart/reports.rs) measures
from boot for initialization and other boot-timed packets. For the other
reports it measures from the command response or contact edge. The radio
samples every 20 ms. A measured interval
can shift by one sample when its endpoints round in opposite directions.
The safety stop may publish earlier than the original. It must still meet
the deadline and preserve packet order. Within a burst the check also
bounds the time between packets so that two individually valid deadlines
cannot collapse into one transmission. The motor interlock has its own
stricter check.

The [poll check](purifiers/uart/polls.rs) compares consecutive
uninterrupted polls from 5 to 7.5 s after boot and from 5 to 17.5 s after
the first ON. It also checks gaps at the window boundaries and accounts
for intervening serial messages. The total number of polls
also depends on initialization, command latency, competing UART traffic and
the duration of the final readback. It is recorded separately.

Each `POLLS` line accounts for one phase of the same exchange. Windows
are half open, with boundaries at boot, ON acknowledgement, opening,
closure, restart acknowledgement, OFF acknowledgement and the end of
the final readback. The first delay is measured from the phase boundary.
The two histograms count gaps in milliseconds between polls in that phase.
A busy gap contains at least one other output line. Gaps that straddle a
boundary belong to neither histogram. These summaries expose differences
in traffic without exporting serial payloads or changing the cadence oracle.

#### Command polls across the full exchange

A command poll (`get_down`) asks the radio for work. A property report
publishes measurements or state. The tables count these separately.
In the [measured firmware](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/commit/6fd4be96d8749ca448b0fef882e4239d08cc4276),
all 16 comparisons matched the packet plans above. The total number of
command polls differed in 15 of them.

Each arrow goes from the factory result to the candidate. The first
poll is measured from boot in the cloud run. The last six columns
split the cloud poll count difference by phase, candidate minus factory.
The phases use each image's own acknowledgements and may differ in length.

| Profile | Offline polls | Cloud polls | First poll (ms) | Boot | On | Open | Closed | Restart | Off |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| mb3 | 203 → 215 | 189 → 215 | 1520 → 80 | +11 | +10 | +1 | 0 | +2 | +2 |
| meb1 | 156 → 178 | 154 → 178 | 2540 → 180 | +13 | +4 | +7 | -1 | 0 | +1 |
| mb5 | 256 → 263 | 257 → 263 | 1720 → 200 | +11 | -1 | -1 | -1 | -1 | -1 |
| vb4 | 235 → 259 | 232 → 260 | 1860 → 200 | +17 | +8 | +1 | -1 | +4 | -1 |
| za1 | 100 → 99 | 100 → 99 | 460 → 300 | +1 | -1 | 0 | -1 | 0 | 0 |
| mb4 | 216 → 216 | 215 → 216 | 2360 → 2340 | +1 | +1 | -1 | 0 | 0 | 0 |
| mb4a | 173 → 177 | 173 → 177 | 2380 → 2360 | +1 | +1 | 0 | 0 | +1 | +1 |
| rmb1 | 157 → 167 | 163 → 165 | 60 → 60 | 0 | +1 | 0 | 0 | +2 | -1 |

For 4 Pro online, 17 of the 28 additional polls occurred during startup.
Another eight occurred in the ON window, where the first poll followed
the acknowledgement by 220 ms on the candidate and 1,280 ms on the
factory controller. The quiet interval was 140 ms on both. Both sent
31 reports. For Elite offline the factory controller polled twice while
the contact was open, 880 ms apart. The candidate polled eight times
at 200 ms intervals. Delaying the first poll or blocking the link during
a safety stop would delay commands. We keep the link responsive and
record these differences separately from the report deadlines.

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

Each purifier pair receives the [same sequence](purifiers/scenario.rs).
The [oracle](purifiers/oracle.rs) checks identity, polling,
power, a 74 µg/m³ input, settled Auto command, an open contact and closure
without a restart. The differences in clock timing below are deliberate. They do not exempt a candidate from the zero-clock requirement.

| Model | Profile | Original entry | Candidate | Additional evidence outside this comparison |
| --- | --- | --- | --- | --- |
| 3H | mb3 | Captured loader | Packed image | [Slot selection, interrupted transfers and recovery](../stock-bootloader/README.md#3h-loader) |
| Elite | meb1 | Application | Packed image | [In-application receiver](../cortexsim/tests/update/receiver.rs) |
| 4 | mb5 | Application | Packed image | [Page mark and reset](../cortexsim/tests/update/page_mark.rs) |
| 4 Pro | vb4 | Application | Packed image, 0 Hz instead of 2 Hz at rest | [Page mark and reset](../cortexsim/tests/update/page_mark.rs) |
| Smartmi | za1 | Application | Packed image, 0 Hz instead of 2 Hz at rest | [Page mark and reset](../cortexsim/tests/update/page_mark.rs) |
| 3C | mb4 | Application | Packed application | [Combined key and refusal of updates](../cortexsim/tests/segmented.rs) |
| 3C | mb4a | Application | Packed application | [Separate mode key and refusal of updates](../cortexsim/tests/segmented.rs) |
| 4 Lite | rmb1 | Application | Packed application | [Climate CRC, mode key and refusal of updates](../cortexsim/tests/segmented.rs) |

### Auto target

At 74 µg/m³ the original follows its own speed policy and the candidate
uses [the default continuous curve](../../docs/apps/purifier/auto-curve.md). The
[profile expectations](purifiers/profiles.rs) pin both
timer frequencies independently. The log identifies the intentional difference
as `AutoClockHz`. A mismatch on either side fails comparison. The input,
readback, observation time, UART schedule and interlock checks still apply.

### Fan speed feedback on 3C and 4 Lite

The [motor comparison](purifiers/scenario/motor.rs) checks Sleep on both
network settings. The offline run continues through Favorite, loss of
feedback and a restart request. The original accepts a remote restart after
the stall. The candidate requires a fresh local press.

MIoT GET `9:1` returns the last completed speed measurement. Three quantities
matter when interpreting the [Favorite sweep](purifiers/scenario/motor.rs).
The timer commands a frequency, the simulated rotor returns feedback (FG)
pulses, and the controller counts those pulses in its own time window.
The test's last second of FG counts can overlap two controller windows.

The [polling motor adapter](../../mcu/apps/purifier/src/motor/polled.rs) counts rising
edges. Its [speed meter](../../mcu/crates/purifier-core/src/rpm.rs) uses
`floor(pulses × 60000 / (15 × elapsed_ms))` once at least 1,000 ms have
elapsed. All three profiles use 15 pulses per revolution. Keep this common
calculation even when an original reports a different speed.

#### 4 Lite counts beyond one second

On [rmb1](../../docs/boards/purifier/rmb1-board.md) 0058 each PA6 rising edge increments
the count. The original reports four times the count, assuming one second.
Two timing effects extend its window.

1. At 48 MHz, TIM16 with PSC 48 and ARR 10,000 takes
   `(48 + 1) × (10000 + 1) = 490049` cycles per update. The software
   countdown of 100 updates therefore lasts about 1,020.94 ms.
2. The main loop reloads the countdown and samples the counter after expiry.
   Feedback interrupts continue while the loop drives the panel. The window
   depends on the delay at both ends, so the error varies between readings.

At Favorite level 14 both images commanded a 2,110 µs period. The last
second of the test contained 474 pulses for each image. The original's
window contained 499 pulses across 103 timer intervals and it returned
1,996 RPM. The candidate returned 1,896 RPM. A separate replay sampled
every 100 µs reproduced 499 edges and 499 interrupt acknowledgements in
1,053.3 ms. Panel activity on PB7, PB10 and PB11 continued during the
39.5 ms wait after expiry. Normalizing those 499 pulses by the measured
duration gives about 1,895 RPM. A fixed 100 RPM correction would be wrong.

#### 3C samples different parts of coast-down

Both [mb4](../../docs/boards/purifier/mb4-board.md) 0006 and
[mb4a](../../docs/boards/purifier/mb4a-board.md) 0012 count PA5 rising edges and multiply
the count by four. They check elapsed SysTick milliseconds in the main loop.
All 169 sampled windows with an active command on mb4 and 168 on mb4a
lasted 1,000 ticks (1,000 ms at 1 ms resolution). Neither showed the long
TIM16 windows seen on 4 Lite.

The largest differences at the ten-second read occurred on the step down
to 300 RPM. The rotor was still slowing. The candidate sampled earlier,
when it was turning faster. Times below are relative to each image's
transition to the 75 Hz command, sampled at 1 ms resolution.

| Profile | Window end, original / candidate | Pulses in each controller window | GET 9:1, original / candidate |
| --- | --- | --- | --- |
| mb4 0006 | 10,063 / 9,497 ms | 85 / 88 | 340 / 352 RPM |
| mb4a 0012 | 9,981 / 9,537 ms | 86 / 88 | 344 / 352 RPM |

At the other eight ten-second reads, mb4 matched throughout. On mb4a
the original reported one pulse less at requests of 1,279 and 2,000 RPM
(1,272 vs 1,276 and 1,996 vs 2,000 RPM). The sweep compares rounded Hz.
On each revision three periods matched exactly and six were 1 µs longer
on the original. At 1,279 RPM both periods were 3,135 µs. At 2,000 RPM
the original used 2,001 µs and the [candidate](../../mcu/apps/purifier/src/runtime/cooperative/registers.rs)
used 2,000 µs. Window alignment and timer rounding matter at single-pulse
resolution.

#### Reproducing the measurement

The [offline run](purifiers/scenario/motor.rs) checks the initial three-second
sweep, stall and restart. It then selects Favorite, waits three seconds
and repeats the [ordered levels](purifiers/profiles.rs). After each write
it waits three seconds, reads `9:1`, waits six seconds, counts FG for one
second and reads `9:1` again. The GET transactions also take time.

The first step must show deceleration with residual inertia. At the other
steps the final second allows one pulse of phase difference from the
rounded command. Each original must reproduce its pinned ten-second
readings. The candidate must settle within four RPM of the command, even
on a reference with a stretched counting window. The separate timing
investigation above recorded the command periods and controller window
boundaries independently of GET. The automated comparison observes the
timer, pulses and radio values. Simulated inertia and instruction timing
limit what these results predict about a physical fan.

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
reference times in the [factory expectations](purifiers/profiles.rs)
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
preclude installation. Only [recorded unit runs](../../docs/validation/units.md) constitute
physical evidence for the specific images listed there.

## Smartmi fans and humidifier

The same job calls [smartmi.sh](smartmi.sh) with its private temporary
directory. The [six additional transfers](smartmi/pins.tsv) use the
same provider and the full transfer digest for retrieval. The adapter verifies
the payload digest separately. Fresh boots for each script exercise the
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

Each input is checked again inside the [test process](purifiers/source.rs).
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
failure for one network state can enter the [exception registry](purifiers/exceptions.rs).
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
