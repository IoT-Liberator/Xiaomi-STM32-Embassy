# Runs on real units

These tables record historical runs and release artifacts. Each result
applies to the tested build and unit. The 0.9.5 record distinguishes the
qualified files from earlier local candidates.
The 0.9.4 runs predate the
[fixed-point interpolation](../apps/purifier/auto-curve.md) in 0.9.5.

| Model | On a real unit | In the simulator |
|---|---|---|
| 3H | 0.9.4 and 0.9.5 on two units | [Packed application scenarios](../../sim/cortexsim/README.md) for `mb3` |
| 4 Pro | 0.9.3, 0.9.4 and 0.9.5 | Packed application scenarios for `vb4` |
| Elite, 4, Smartmi, 3C, 4 Lite | Nothing | Packed application scenarios for `meb1`, `mb5`, `za1`, `mb4`, `mb4a` and `rmb1` |

The simulator column describes the [CI jobs](../development/ci.md) for a revision.
It does not record their results or a run of a private firmware image.

Earlier recovery tests returned a 3H and a 4 Pro to their original firmware
through the original loader. The [update paths for Elite, 4 and Smartmi](../firmware/update-entry.md#the-file-for-each-model)
have only been exercised in simulation. Both 3C revisions and the 4 Lite
refuse MCU updates pending [loader evidence](../../sim/cortexsim/firmware/segmented/README.md).

## Release qualification for 0.9.5, 1 January 2027

Two Mi Air Purifier 3H units and one Xiaomi Smart Air Purifier 4 Pro
ran the signed packages from [build 296d9aed](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/commit/296d9aed4094ea2319ec8bbb805e4ef0835238a7).
Each started with MCU `0.9.5+84fb3447` and an existing stock backup.

The radio was updated first using authenticated same-version installation
of a signed local ESP32 9005 build. The first request on 3H A omitted
`same_version` and stopped at 0%. The explicit request succeeded.
After each restart, live Matter reads on endpoint 1, cluster `0xFFF2FC00`,
listed attributes 53 and 54 and command 11. The two radio builds reported
the same version. The lists distinguish their interfaces but cannot
identify the running binary by digest.

Each MCU installation completed with an idle job, 100% transfer, result 0
and boot 4. All three units reported `0.9.5+296d9aed` on `91:5`. The
reported backup lengths, power state and mode were unchanged.

| Unit | 91:4 | Hours before MCU update | Hours after boot | Final hours | Life (%) | RPM | Target (RPM) |
|---|---|---:|---:|---:|---:|---:|---:|
| 3H A | `203700,009e3240` | 658 | 658 | 659 | 81 | 391–399 | 396 |
| 3H B | `203700,009e3240` | 528 | 528 | 529 | 84 | 398–406 | 400 |
| 4 Pro | `227324,90967938` | 438 | 438 | 439 | 94 | 490–495 | 495 |

The three runs overlapped for 3,603.9 seconds. All 183 sample sets were
complete, 61 per unit. Mode stayed at 1, all three motors were running
at every reading and no unit reported a fault. Each counter advanced by
one weighted hour. No reset or filter adjustment was requested.

All three reported policy 2 on `91:60` and activated carbon enabled on
`91:63`. Six individual Matter reads returned `true` for attribute 53
and `2` for attribute 54. This confirms Bézier availability. The run did
not change profiles, bindings or carbon settings.

The following SHA-256 digests identify the signed distribution files.
The [release table](#files-for-a-release) records the native images inside them.

- `mb3.signed.bin` — `d9f871ef2317d09445ee47182e855f9d7c6448ffc754db72a27f581c9c926df3`
- `vb4.signed.bin` — `b2afedc64f73d27c27b914e0df70b2d4dfc87a789f7483f593cf1840c6bebeaa`

## Filter clock retest, 1 January 2027

These observations apply to the intermediate MCU build `0.9.5+84fb3447`
with the same signed local ESP32 9005 image as the run below. All three units
confirmed the new build and reported an idle update job at 100%, result 0,
boot 4. The monitor only read properties.

| Unit | `91:4` bytes, CRC-32 | Weighted hours before → at boot → final | Remaining life | Measured RPM | Target RPM |
| --- | --- | --- | --- | --- | --- |
| 3H A | `200856,355490ef` | 643 → 643 → 645 | 81% | 630–2175 | 628–2148 |
| 3H B | `200856,355490ef` | 513 → 513 → 515 | 85% | 486–2155 | 484–2148 |
| 4 Pro | `227324,1f8a954f` | 423 → 424 → 425 | 94% | 594–1649 | 596–1650 |

The common run lasted 4,678 seconds. Of 232 sample sets, one GET on 3H A
returned an incomplete group. After the gap each unit provided 60 consecutive
complete sets spanning 3,613 common seconds. No unit reported a fault.
Hour changes stayed within the maximum weighted rate allowing for rounding.
After the first hour all three changed from mode 1 to 2. Unit B later returned
to mode 1. The monitor did not record the origin of these commands.

The previous build had already reached 423 hours on the 4 Pro. The retest
neither erased that counter nor established its correct historical value.
Later firmware revisions require their own qualification.

## Unsuccessful filter qualification, 1 January 2027

Two 3H units and one 4 Pro received a signed ESP32 0.9.5 update from
0.9.4. Each radio confirmed its restart with MCU `0.9.5+820b38a6` still
running. The radios then installed signed [MSIG v2 packages](../firmware/image-formats.md)
for MCU `0.9.5+d3f7aa34`. All three reported the expected build on `91:5`,
an idle update job, 100% progress, result 0 and confirmed boot (4).
The stored backup sizes stayed unchanged.

| Unit | `91:4` bytes, CRC-32 | Transfer display | Filter before and after | Filter during run (%) | Measured RPM | Target RPM |
| --- | --- | --- | --- | ---: | ---: | ---: |
| 3H A | `200856,045f93a8` | 100% → 100% | 81% → 81% | 81 | 654–694 | 656–692 |
| 3H B | `200856,045f93a8` | 100% → 100% | 85% → 85% | 85 | 502–758 | 500–760 |
| 4 Pro | `227324,74e00cb8` | 99% → 100% | 100% → 100% | 98–100 | 574–590 | 576–588 |

Each unit supplied 61 samples over a common hour. None reported a fault.
On the 4 Pro, the first 46 samples showed 100% remaining filter life, the next
14 showed 99% and the last showed 98%. Subsequent reads of `4:3` showed
148, 151 and 155 weighted hours over just 88 seconds. Even the maximum
[wear rate](../apps/purifier/filter-life.md#shared-wear-calculation)
can add only 176 weighted seconds in that time. The update completed,
but the build failed qualification.

A regression test reproduced excess wear by supplying a timestamp one
millisecond behind the last charged boundary. The earlier implementation
treated it as a long elapsed interval and kept charging on every subsequent
pass. The physical run did not capture the clock samples or the raw tag
page. It cannot establish the triggering event or how much wear reached
the tag. This incident is distinct from the earlier drop in used hours.

## Local test on three purifiers, 30 December 2026

The [development applications](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/actions/runs/52704844254)
were signed locally. All three units reported MCU `0.9.5+820b38a6`,
boot status 4 and no MCU fault. The ESP32 remained on 0.9.4. This run
checked startup and immediate telemetry. It predates the RFID correction.

| Unit | MCU bytes and CRC-32 | Transfer display | Filter before and after |
| --- | --- | ---: | --- |
| 3H A | `201752,1180bdad` | 100% | 82% → 82% |
| 3H B | `201752,1180bdad` | 100% | 86% → 86% |
| 4 Pro | `227324,1faea870` | 99% | 77% → 100% |

### Filter observation on 4 Pro

The 4 Pro reported 77% before the update to MCU `0.9.5+820b38a6` and 100%,
zero whole hours and 291 days remaining within 25 seconds of reboot.
The operator reported no intervention. The UID and product fields matched
the earlier record. Neither the first page 8 read nor the complete startup
UART exchange was recorded. The original cause of the low reading is unknown.

The first change preceded the 300-second checkpoint. In simulation the
earlier writer could subsequently overwrite a higher value on the same
tag. The [regression](../apps/purifier/filter-life.md#synchronizing-the-same-tag) exercises
that second step separately. The unit reported successful boot despite
the companion showing 99% transfer progress.

## Local build on three units, 28 December 2026

Two 3H units and one 4 Pro went directly from `0.9.4+d4c6150b` to
`0.9.4+d941ba40` on their original loaders. Both builds report `0904` on
the wire. [Property `91:5`](../protocols/service-91/README.md#faults-and-identity) identifies
the build. The tested MCU commit was `d941ba40e7dc70a9331d6768ff4d57a2c5419070`.

The ESP32 companion running 0.9.3 downloaded the MCU file over the LAN
and verified its signature.
Each unit reported `result=0` and `boot=4` on the first attempt. Elapsed
time runs from the install request to the first poll confirming the new image.
The companion then updated to local build 0.9.4 and confirmed its own boot.
Progress is the last percentage reported for the MCU transfer. RPM, filter
life and fault status come from the LAN readback after both updates.

| Unit | Elapsed | Progress | `91:4` bytes, CRC-32 | Measured / target RPM | Filter life | MCU faults |
| --- | ---: | ---: | --- | ---: | ---: | ---: |
| 3H A | 48 s | 100% | `199880,69e44941` | 2147 / 2148 | 84% | 0 |
| 3H B | 47 s | 100% | `199880,69e44941` | 2155 / 2148 | 87% | 0 |
| 4 Pro | 73 s | 99% | `227324,801bcacb` | 1648 / 1650 | 78% | 0 |

In this run the 3H reported the slot with the v1 signature. The 4 Pro
reported the program region. For new [v2 packages](../firmware/signing.md)
the 3H reports the native slot and the signature stays on the radio.
A host test reproduced the 99% reading on the 4 Pro when the final block and
end-of-transfer acknowledgements both arrived between two progress polls
on the ESP32. All three units returned the expected length, CRC and build
ID, including after the companion restarted.

All three retained power state, mode and filter life. PM2.5, temperature and
relative humidity returned readings. The original MCU backups remained in the
companion stores. This run covered the upgrade and immediate readback only.
It did not exercise restoration, long-term operation or fault injection.
The local build is outside the release table below.

## One-hour run on a 3H and a 4 Pro, 28–29 December 2026

One unit per model updated from `0.9.4+d941ba40` to `0.9.4+ac58973f` over
the LAN. The ESP32 stayed on 0.9.4. Both companions retained their original
MCU backup and reported `result=0` and `boot=4`. The 4 Pro still reported
99% transfer progress. The monitoring computer slept during that transfer.
The original polling session timed out. A fresh connection confirmed the
expected build and CRC before the observation period began.

Each unit answered 61 polls spanning more than one hour. All polls returned
the same build, CRC, power state, mode, filter percentage and last stop
(`91:7` was `1,3,5`, an update). Both fault readings stayed at zero.
ESP32 uptime increased throughout. No restart was observed. Sampling once
a minute cannot rule out every transient between polls.

| Model | `91:4` bytes, CRC-32 | Measured RPM | Target RPM | Largest paired difference | Filter life | PM2.5 (µg/m³) | Temperature (°C) | RH |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 3H | `202872,2e8600d4` | 390–395 | 392 | 3 RPM | 83% | 4–5 | 24.9–25.1 | 43% |
| 4 Pro | `227324,cb1c4e62` | 491–495 | 491–493 | 4 RPM | 77% | 2–4 | 23.4–24.1 | 51–56% |

The devices ran the signed files before the merge. After the merge,
a clean build of the same source commit on the main branch reproduced both
unsigned packages byte for byte. The two later changes on the merged branch
affected simulator tests only.

The signed files used for this run have the following SHA-256 digests.
The release table below identifies the packer output before signing.

- `mb3.signed.bin` — `ecd39f97e80cb16351fcfda34028760b996d44855f53750274ddc13fd0a04e4a`
- `vb4.signed.bin` — `c5a1e462a40753aa795e53eb7a7e5933bad8e13293e8a0676403c9c97dea2896`

## Auto response on a 3H and a 4 Pro, 29 December 2026

One unit per model updated over the LAN from `0.9.4+ac58973f` to
`0.9.4+f340234a`. The ESP32 companions stayed on 0.9.4 and retained both
original backups. The first install request succeeded on each unit.
The 3H reached 100% and the 4 Pro still showed 99% at completion.
Both reported `idle`, `result=0` and `boot=4`. We checked the running
build and CRC independently of the progress display.

The paired observation started after both boots. Each poll returned the
expected firmware and CRC, zero device and MCU faults, and unchanged power,
mode, filter life and last stop. Companion uptime increased throughout.
One-minute sampling cannot rule out a transient between polls. This run
did not qualify a gas sensor, Matter bindings or other hardware models.

| Model | Polls | Span | `91:4` bytes, CRC-32 | Measured RPM | Target RPM | Largest paired difference | Filter life | PM2.5 (µg/m³) | Temperature (°C) | RH | Last stop `91:7` |
|---|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|---|
| 3H | 61 | 3608.8 s | `203416,fce1a043` | 391–395 | 392 | 3 RPM | 83% | 4–5 | 24.6–24.9 | 43% | `1,2,5` |
| 4 Pro | 61 | 3608.8 s | `227324,9a0e58f4` | 491–495 | 494 | 3 RPM | 77% | 2–4 | 22.5–22.8 | 53–56% | `1,3,5` |

After integration, a clean build of the tested commit on main reproduced
both packer outputs byte for byte. The following SHA-256 digests identify
the signed copies installed during the run.

- `mb3.signed.bin` — `d9bcd8aef226e1814a7164090fe2d192645d6f8feaee6907d409aa8436532c13`
- `vb4.signed.bin` — `a0b1f9e46338366e1e01bc453bad5bc95fb7791e303db8cacc67cf7bff5bc120`

## Files for a release

The table identifies unsigned packer output for builds tested on a unit.
[`cargo xtask release`](../../mcu/xtask/src/release.rs) accepts signed copies
for 3H and 4 Pro only. It checks the signature against the release key,
extracts the native file, rejects embedded source paths and compares
the packer SHA-256, version and build ID with this table. Only
[3H format 1](../firmware/signing.md#compatibility-with-094) needs a
separate copy to reconstruct the unsigned fingerprint. The [CI builds](../development/ci.md)
cover all eight profiles independently of release eligibility.

| Model | Selector | Version | Commit | Bytes | SHA-256 |
|---|---|---|---|---:|---|
| 3H | `mb3` | 0.9.4 | `d4c6150b4d4d362eb12e030e5eea318ac4d90fa5` | 202776 | `9214b4f354cc4a3c1b15117d3d492ee0b68bed3717159d4232e2ad394856df68` |
| 3H | `mb3` | 0.9.4 | `ac58973fc03e2ab472083274deace3fdc3c47f8e` | 202872 | `8404d96d51d111d7add4974a5b1044eb41edd7773ddcd3f466cf146e67caf122` |
| 3H | `mb3` | 0.9.4 | `f340234a06f30b2acc37f9dd8f4dfa41ebaeb35f` | 203416 | `cce4da5eff54c0704b7a75368d728345fbebd1d4d7efaeeb5422488e9275d468` |
| 3H | `mb3` | 0.9.5 | `296d9aed4094ea2319ec8bbb805e4ef0835238a7` | 203700 | `9b28f754f51518c0304f923dfe32e5de55f815b0baf6b62d5087b8776c9f866c` |
| Elite | `meb1` | — | — | — | — |
| 4 | `mb5` | — | — | — | — |
| 4 Pro | `vb4` | 0.9.3 | `6a6e8e9ee68297a29b27f7f621ae667bb3b901d0` | 227330 | `323143155f4d4407b4bde273599b84b6914b66135367bdbde1a0702d27e31d1e` |
| 4 Pro | `vb4` | 0.9.4 | `d4c6150b4d4d362eb12e030e5eea318ac4d90fa5` | 227330 | `d2514ff1e568a6d72bbdb317dc813a4683d6c3caa6609725413a99020ac7ea33` |
| 4 Pro | `vb4` | 0.9.4 | `ac58973fc03e2ab472083274deace3fdc3c47f8e` | 227330 | `c0130804ac8e3130e86bb13523cfbe14aad50493ffa3feb5958b223fd8e59a46` |
| 4 Pro | `vb4` | 0.9.4 | `f340234a06f30b2acc37f9dd8f4dfa41ebaeb35f` | 227330 | `3a257d394faed0e5f2122c5a61a40765dc02f1d6fd21c5f2c3ed97211062ad85` |
| 4 Pro | `vb4` | 0.9.5 | `296d9aed4094ea2319ec8bbb805e4ef0835238a7` | 227330 | `109a4321d75bc6d12fb9f14b8b49c5fc2e2ebba67c5b4cfb7281d1221093a288` |
| Smartmi | `za1` | — | — | — | — |

- **3H, 0.9.4+d4c6150b**: sent over the local network by the companion to two units with an earlier
  Rust firmware on 25 December 2026. The original loader took it at the first
  attempt in 47 s on each unit. `91:5` names this file, and `91:4` the length and CRC of its signed
  copy, which differs in the first 136 bytes: CRC and signature. Fan at its target speed,
  particle sensor, temperature and humidity answer without a fault, and the stored settings
  and the filter's life are kept. The manual level starts at 1 again, as on the original in
  the simulator. One of the two was read every ten minutes for an hour, without a fault or
  a restart. **`cargo xtask release` refuses this file**: it holds paths of the machine that
  built it.
- **4 Pro, 0.9.3**: taken by the original loader over `miIO.ota`. It ran with the original
  ESP32 firmware and with the companion's 0.9.3. This file was built from the
  sources of the commit before it was made, so its `91:5` names no commit.
- **4 Pro, 0.9.4+d4c6150b**: sent over the local network by the companion, which has it signed, and
  taken by the original loader at the first attempt in 74 s on 25 December
  2026. `91:4` and `91:5` name this file. Fan at its target speed, particle sensor, temperature
  and humidity answer without a fault, and the stored settings and the filter's life are kept.

## Add a run

Record development runs separately with the build ID and readback.
The release tool looks up candidate files in the six-column table above. A matching row alone does not qualify an image for release.

For a release candidate, build from a clean commit on `main`. On the unit,
`91:5` then names that commit. [Property `91:4`](../protocols/service-91/README.md#faults-and-identity)
reports the running slot on 3H and the program region on the other boards. Add the
row in a pull request of its own. No serial numbers, tokens, tag numbers or names
of units.
