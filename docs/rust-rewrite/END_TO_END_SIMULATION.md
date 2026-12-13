# Simulating the whole installation and the way back (issue #49)

This document traces the development of the two-processor tests. The
[ESP32 repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the ESP32 application, sender, test keys generated at build time,
and `sim/e2e/`. Paths under `mcu/`, `sim/standin/`, `sim/renode/` and
`sim/stock-bootloader/` refer to this STM32 repository. For the current
commands, see [local validation](LOCAL_VALIDATION.md).

A simulation shows that our parts agree with each other and with what our documents say about
the manufacturer's parts. It does not show that those documents are right about a unit.

The goal: the complete installation and the way back, exercised in CI. The ESP32 from a
stock-like state to this firmware with its trial, confirmation and roll-back
([BOOT_HEALTH.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/BOOT_HEALTH.md)); the STM32 from the stock application through the stock
bootloader to the Rust application, driven by the ESP32's own sender
([MCU_UPDATE.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md)); the downgrade of both; power cuts where they matter.

## 1. What exists, and what each piece proves

| Piece | Where | It proves | It does not |
|---|---|---|---|
| MCU application in Renode | `sim/renode/tests/*.robot`, 14 suites, `cargo xtask sim` | The Rust application on a model of the board: safety, link, sensors, faults. `update.robot`: Begin, standstill, Ready, Finish, the flag byte, the reset request | What happens after that reset. The frames come from a test script, not from the ESP32's code |
| Stock bootloader in an emulator | `sim/stock-bootloader`, [STOCK_BOOTLOADER.md](STOCK_BOOTLOADER.md) | The unmodified bootloader: boot decision, window, receiver, power cuts between flash operations. Our packed image under it: hand-off, update entry, boot-attempt stage | Anything on CI: the bootloader is private, so these tests skip there. The host is a Python script, not the firmware's sender. The application runs for a few instructions only |
| Sender, update link, store on the host | `tests/stm32_update_*_test.c` | The ESP32's C sources against a C model of the bootloader and scripted MIIO lines; the store on NOR flash that loses power inside any operation | Agreement with the real Rust firmware or with the real bootloader: both models were written by the same hand as the sender |
| Boot health on the host | `tests/boot_health_test.c` | The firmware's own `app_main()` and `boot_health.c` on a model unit (two slots, otadata, NVS record, RTC memory, a bootloader with the one rule), more than 7,000 fault points | An MCU: "the MCU answered a full readback" is an input of the model. The Xtensa binary, the real bootloader |

**What no test joined before this work:**

1. The ESP32's sender and hand-over with the Rust firmware's update entry. Each was tested
   against a script written for it.
2. Either of them with a bootloader on CI, and the update entry with what follows it: the
   window, the transfer, the copy, the start of the new image.
3. The MCU update with the ESP32's boot health check, which needs the MCU's readback to confirm
   an image.
4. The two directions in sequence on one unit, and a power cut in one processor while the other
   carries on.

The first slice joins 1, 2 and the MCU half of 4.

## 2. How the ESP32 takes part

### (a) The real ESP32 image in a simulator of the chip

**Renode.** The pinned release is 1.16.1 (`.github/workflows/renode.yml`, by hash). Its
installation was inspected: of 116 files in `platforms/cpus` one is Xtensa,
`xtensa-sample-controller.repl`, a core of type `sample_controller` with plain memories and a
semihosting UART (`scripts/single-node/xtensa.resc` runs a Zephyr hello-world on it). No file
of the installation names the ESP32: no SoC description, no model of its ROM, flash mapping,
UART, timers, RTC or eFuse. The supported-boards list of the Renode documentation shows the
same single Xtensa entry. Running our image there means writing those models first.
**Not available.**

**Espressif's QEMU fork** (`qemu-system-xtensa -M esp32`; neither the development machine nor
the runners have it, so this is from its documentation: the fork's `qemu/esp32/README.md` in
`espressif/esp-toolchain-docs` and the ESP-IDF "QEMU Emulator" guide, read 2026-12-01):

| Question | Answer from the documentation |
|---|---|
| Flash | A raw image (`esptool merge_bin --fill-flash-size`, `-drive file=…,if=mtd,format=raw`), 2 to 16 MB. The bootloader, partition table and application in it are executed, so a 4 MB image with the manufacturer's partition table, an otadata we write and two slots can be started |
| UART | `-serial tcp::PORT,server,nowait` for the console UART. Whether UART1, the MCU link, can be put on a second socket is **not stated**; to be tried |
| Wi-Fi, Bluetooth | Not mentioned as emulated. Networking is an OpenCores Ethernet MAC (`-nic user,model=open_eth`) |
| eFuse, flash encryption, secure boot v2 | Emulated |
| Watchdogs | Timer-group watchdogs yes; "the RTC watchdog timer is not emulated yet" |
| Reset, RTC memory across a reset, loss of power | Not stated. The boot health check keeps its count in RTC memory, so this decides whether a roll-back can be shown there at all; to be tried |
| Time | Not stated; QEMU runs on host time, Renode on virtual time |
| Installation | `idf_tools.py install qemu-xtensa`; `idf.py qemu` |

What it would take: a `sim` variant of the firmware with Ethernet in place of the Wi-Fi broker
(the broker's start-up and "the station has an address" are inputs of the boot health rule, so
the variant changes the code under test exactly where the trial is decided); a bootloader built
by us in place of the manufacturer's, which is private, and a stand-in in the stock slot; a
bridge between QEMU's host time and Renode's virtual time; QEMU and the ESP-IDF toolchain in the
job. A roll-back is three starts of 60 s or 300 s **in real time**: 3.5 or 15 minutes per
scenario, and power-cut sweeps multiply that.

| | Cost | Fidelity | CI time |
|---|---|---|---|
| (a) QEMU | weeks: firmware variant, bridge, two unknowns above | the Xtensa binary, FreeRTOS, the flash driver and our build's bootloader. Not Wi-Fi, not the manufacturer's bootloader, and not the same network code as a unit | the firmware build, then real time: 4 to 15 minutes per roll-back scenario |

### (b) The host build of the ESP32's update code, on the simulated MCU's UART

The firmware keeps its decisions in C without platform calls so that they can be tested on the
host: the sender takes bytes and time and returns bytes; the boot health core takes a port of
seven functions. A host process that links those sources can stand where the ESP32 stands, with
Renode's USART1 on a socket terminal (`emulation CreateServerSocketTerminal`, measured in the
first slice) and the simulation's virtual time as its clock.

| | Cost | Fidelity | CI time |
|---|---|---|---|
| (b) host build | days per scenario group; the first slice took the MCU half | the same C sources the firmware links, in the order `mcu_port.c` calls them. Not the Xtensa binary, FreeRTOS, the UART driver, the flash driver, or any bootloader of the ESP32 | virtual time, and no waiting for the host's clock; the whole first slice is under two minutes of test time in the development container |

### (c) A mix

(b) for everything that is decided by logic, which is every scenario of section 4; and one run
of the real image in QEMU for what only the binary can show: that it starts from the slot the
otadata names on the manufacturer's partition layout, that the flash driver writes the otadata
entry the plan computed, and that RTC memory keeps the count across `esp_restart()`.

### Choice

**(b) now; the QEMU part of (c) last and optional, nightly, once its two unknowns are tried.**
Reasons: every scenario asked for is decided by code that already builds for the host; virtual
time makes the 300-second deadlines and the power-cut sweeps affordable; and QEMU would still
not run the manufacturer's bootloader, which is the part of the ESP32 side this project knows
least about. What (b) gives up is listed in section 5 and stays for hardware either way.

For the MCU the simulator is **Renode, not the emulator harness**: the harness delivers one
interrupt (SysTick) and runs the application for its first instructions only, which is enough
for a bootloader and not for an application that has to answer the MIIO poll, stop a fan and
wait for standstill before it enters the bootloader. Renode already runs that application with
its board model. The harness keeps the job it is good at: holding the stand-in bootloader to
the real one (section 3).

## 3. What stands in for the manufacturer's images

None of them is in this repository, and none will be.

| Image | Stand-in | Written from | Held to the real thing by |
|---|---|---|---|
| STM32 bootloader | `sim/standin`, `boot-standin`: 5 KiB of Rust for the real processor, so the same binary runs in Renode and in the emulator harness | STOCK_BOOTLOADER.md | `sim/stock-bootloader/tests/test_standin.py`: the stock bootloader's own test bodies run on it (CI); with the private capture, 17 scenarios side by side on both, comparing every link byte, every flash operation and the final flash (skips without the capture) |
| STM32 stock application | `stock-app-standin`: polls, takes `update_fw`, writes the flag, resets | the host model `MCU_APP_ENTERS`; the flag write of STOCK_BOOTLOADER.md section 4.1 | nothing: how the real application enters its bootloader is question Q1. An assumption with a name |
| ESP32 stock bootloader | (not built yet) the one rule BOOT_HEALTH.md assumes: start the slot of the otadata entry with the highest valid sequence number. The model unit of `tests/boot_health_test.c` already has it | BOOT_HEALTH.md | on real 3H units (2026-12-11) the stock bootloader started the slot this firmware selected, at installation and at updates; the tests run every scenario under that rule and under the rule of a current ESP-IDF bootloader |

The side-by-side run found three things the document did not say, now in STOCK_BOOTLOADER.md
section 6: the receiver erases sectors 2, 6 and 7 and only then programs the flag byte with
0xFF; once a block has arrived, its waits are silent and 32 of them end the transfer after
16.5 s without a fall-back to checksum mode; and the `result` line ends with a carriage return.
The stand-in was corrected to the first two; the third it had from the existing tests.

Renode 1.16.1 itself needed two repairs for this ([SIMULATION.md](SIMULATION.md)): its flash
controller erases only part of sectors 4 and 5, and it has no mirror of the flash at address 0,
so a reset left the processor without a program.

## 4. Scenarios

"Renode" is `sim/renode/tests/e2e_update.robot` with the host process `sim/e2e/update_host.c`.
Durations are test time measured in the development container (arm64); the CI figure is in
section 7.

### Implemented (first slice)

The times below are from a run before 2026-12-09, when the two firmwares still had an earlier
binary link. Since then every MCU is on MIIO, and the ESP32 side is the MIIO engine with service
91 ([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md); `sim/e2e/update_host.c`); the rows describe that
suite. E1, the way back with no EEPROM backup stored, no longer exists, because the way back has
no EEPROM gate ([MCU_UPDATE.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md), "The EEPROM on the way back"). The Renode suite
`e2e_update.robot` follows on the STM32 side.


| # | Scenario | Asserts | Time |
|---|---|---|---|
| U1 | Upgrade: stock application, offer on MIIO, application enters its bootloader, transfer, copy | sender ends `sent`, 100 %; the offer was answered by a `result` line twice (application, then bootloader); primary = this firmware byte for byte; staging = the image as sent; flag 0; the ESP32's probe of 91:1 arms service 91, with the update bit in 91:2; sectors 0–1 and the rest of sector 2 untouched | 13 s |
| D1 | Downgrade: Rust firmware on MIIO, a stock `down update_fw` push of the stored stock image (no hand-over), update entry, transfer | the UART changes hands before the flag is written; sender ends `sent`; primary = stock stand-in; the stock stand-in polls | 5 s |
| R1 | Round trip on one unit: stock → this firmware → stock → this firmware | each step as above | 17 s |
| P1 | MCU power cut in the middle of a transfer (downgrade) | flag reads 0xFF at the cut; sender ends `no-reply` after its eight repeats; the window reopens and closes; the old firmware starts and holds its session again; staging is not a whole image; a repeated request succeeds | 27 s |
| P2 | MCU power cut in the middle of the copy (upgrade) | the processor is stopped at its write to the middle of the image; staging is whole and the primary slot is neither image; after power returns the new firmware runs | 14 s |
| S1 | An image signed with another key: the ESP32 restarts with a firmware that trusts another MCU signing key | `mcu.install app` is refused; the MCU is sent nothing but answers to its polls, no `result` line, flag untouched; the stock stand-in keeps running; the staging slot stays erased; the bootloader's sectors are untouched | 2 s |
| P3 | ESP32 restart in the middle of a transfer | the receiver sends its three cancel bytes after 32 waits; the window closes; the stock stand-in runs unchanged; a repeated request succeeds | 29 s |

### To do, in this order

| # | Scenario | Asserts | Where | Effort |
|---|---|---|---|---|
| 2a | Refused offer: a stock stand-in that answers `error`, one that does not answer, one that answers and does not restart | sender ends `not-accepted` after three offers; no flash operation in the MCU | Renode; two variants of the stand-in application | 1 day |
| 2b | Transfer abort by the receiver (out-of-sequence block, cancel), and a lost acknowledgement of the end of transmission | `cancelled` / `not-confirmed`; old image runs, or the new one is installed at the next start, as MCU_UPDATE.md's table says | Renode; fault injection on the wire in `E2eUpdate.py` | 1 day |
| 2c | Hand-over refused: fan not at standstill, Begin refused, Finish not acknowledged, link lost while Ready | the UART never changes hands; the fan resumes | Renode | 1 day |
| 2d | Power cut at each point of the update entry (before the erase, after it, after the flag) and at the first and last blocks of a transfer | the window opens or the old image starts, as UPDATE_ENTRY.md says | Renode | 1 day |
| 3 | The UART's owner as a whole: `miot_uart.c`, the facade and `link_switch.c` in place of the scripted MIIO answers of the host process; the job's rules (the 90 s refusal after a broken transfer, result codes) | readback healthy after each update; a second request inside 90 s is refused | host process; needs the job's logic out of `stm32_update_job.cpp` into a file without FreeRTOS | 3–5 days |
| 4a | ESP32 first installation, confirmed: stock-like otadata and records, this firmware in the other slot, trial, the MCU's readback from the simulated MCU, a LAN request | confirmed in the first start; record names the image; otadata unchanged | host process: `boot_health.c` and `app_main()` on the model unit of `boot_health_test.c`, with the MCU evidence taken from the live link | 1 week (with 3) |
| 4b | The three-start roll-back: an image that never works | three starts of 60 s, then otadata selects the stock slot, whose bytes are unchanged | same | 2 days |
| 4c | The unreachable-network roll-back: works, no address (and: address, no request) | three starts of 300 s, then the stock slot; with the network back in the second start: confirmed | same; 15 virtual minutes cost seconds | 2 days |
| 4d | Power cuts in the ESP32: at each otadata write, each record write, during a trial with an MCU transfer running | selected slot always bootable; MCU ends in one of its two images | same | 3 days |
| 6 | The whole sequence: ESP32 upgrade, confirmation, MCU upgrade, MCU downgrade, ESP32 back to the stock slot | every intermediate state is one of the documented ones | all of the above | 2 days |
| 7 | The stock bootloader itself in Renode (question Q8), private capture only | the suite of this slice passes on it too | local run; skips on CI | 2 days |
| 8 | The real ESP32 image in QEMU: starts from the selected slot, writes otadata, keeps RTC memory | section 2 (c) | nightly job | 2–3 weeks, after trying the two unknowns |

## 5. What simulation cannot show

These stay for the hardware campaign whatever is simulated:

- **Whether a stock unit can be updated by this route at all**: how the stock application reacts
  to `update_fw` (Q1). The stand-in application is the hopeful case.
- **Real timing**: the window, the erase before the first block request, the receiver's waits
  (Q2), late or split replies (Q7), the UART at 115200 baud with a driver, a FIFO and overruns.
  Flash operations take no time in both simulators.
- **A power cut inside an erase or a program** (Q6). Cuts land between operations.
- **Option bytes, write protection, the hardware watchdog bit** (Q3).
- **The manufacturer's ESP32 bootloader**: its slot rule, what it does with an entry we write
  or an image that fails, whether it clears RTC memory.
- **The parts that are compiled and run nowhere**: `mcu_port.c` (task, lock, driver calls) and
  `stm32_update_job.cpp`. The host process repeats the order of their calls; it is not them.
- **Wi-Fi, BLE, the Cloud relay of the first installation**, and the stock ESP32 firmware's
  update request.
- **The fan really standing still** before the bootloader is entered, and the EEPROM.
- **The stand-in bootloader being wrong where the document is silent.** The side-by-side run
  covers 17 scenarios in an emulator with its own limits (STOCK_BOOTLOADER.md section 9).

## 6. The first slice, as built

```
 host process (sim/e2e/update_host.c)                    Renode machine (ac-m6-b01-e2e.repl)
 ┌──────────────────────────────────────┐   USART1 on    ┌──────────────────────────────────┐
 │ stm32_update_store.c  (image store)  │   a socket     │ sectors 0-1: boot-standin        │
 │ stm32_update_link.c   (prepare, turn)│◄──terminal────►│ primary slot: app-3h (sim build) │
 │ stm32_update_sender.c (offer, XMODEM)│                │           or stock-app-standin   │
 │ miot_uart.c, miot_protocol.c,        │                │ fan, sensors, EEPROM models      │
 │ miot_map_3h.c, miot_ext.c (svc 16)   │                └──────────────────────────────────┘
 └──────────────────────────────────────┘
        ▲ one line per step of virtual time: time and bytes in, bytes out
        └────────── sim/renode/tests/E2eUpdate.py (the wire and the clock) ──────────┘
```

- **Lockstep, not real time.** The library lets the machine run for a step of virtual time (20 ms;
  2 ms while blocks flow), hands
  the bytes the UART produced to the process together with that time, and writes the answer to
  the socket. The sender's and the link's timers therefore run on the MCU's clock; a slow
  runner changes nothing but the duration. A byte written to the socket reaches the UART
  asynchronously, so it can arrive one step late; no assertion depends on which step.
- **The machine starts from its reset vector.** The bootloader stand-in verifies the slot and
  hands off as STOCK_BOOTLOADER.md section 4.3 describes; a reset request of the application or
  the bootloader is a real reset of the machine. The other Renode suites start the application
  directly and stop at the reset.
- **Slot contents are compared byte for byte** with the images, the erased remainder included.
- **The suite can fail.** Checked once by hand with the firmware's existing mutant
  `mutant-update-skips-flag` (the update entry resets without writing the flag): the downgrade test
  fails at "the flag is written". Mutants are not part of the job yet.
- **What stands in inside the host process**: the job's preparation is done by a few lines of
  C in place of `stm32_update_job.cpp`. The MIIO lines are the firmware's own engine with service 91
  (until 2026-12-09 they were a few lines of C).

Run it: `sim/e2e/run.sh` (builds the simulation firmware and its slot image, the stand-ins and
the host process; then `renode-test`). The cross-check: `python -m pytest tests/test_standin.py`
in `sim/stock-bootloader`, with `AP3H_EVIDENCE_DIR` set for the side-by-side part.

## 7. CI

A workflow of its own, `End-to-end update simulation` (`.github/workflows/e2e-sim.yml`), one
job, started by pushes that touch what it joins: the ESP32's update sources, the MIIO engine,
`mcu/`, the stand-ins, the harness, the Renode models and platforms, its own suite. A push that
touches none of these does not start it. It does not run inside `Renode simulation`, whose
`cargo xtask sim` takes about 2.5 hours: the two share the Renode cache and nothing else, and
neither waits for the other.

Measured in the development container (arm64): stand-in tests 1.5 minutes, the Renode suite 1.7 minutes,
builds 3 minutes cold. The runners are several times slower: the first run there took 12 minutes for the
stand-in tests, and its Renode suite ran into the job's limit, most of it spent writing the flash model's
warnings and waiting for the host's clock (both removed since, [SIMULATION.md](SIMULATION.md)). The job prints,
per test, the virtual time and where the host's time went. Budget for the scenarios of section 4, all in
virtual time: 2a–2d add a few minutes, 3 to 6 about as much again. Past 45 minutes on a runner the power-cut
sweeps of the stand-in tests move to a nightly run.

The side-by-side comparison with the stock bootloader cannot run on CI. It is a local gate
before merging a change to `sim/standin` or to STOCK_BOOTLOADER.md, like the other tests that
need the private capture ([CI.md](CI.md)).

## 8. The real ESP32 image in esp-emu, joined to the simulated MCU

`sim/e2e/run-emu.sh` runs the companion ESP32 image in Espressif's esp-emu 1.5.0 and the MCU
firmware, the stand-in bootloader and the stand-in stock application in Renode 1.16.1. Section 2 (a) is
this; `update_host.c` (section 2 (b)) stays until every scenario below has run in the emulator.

**How they are joined.** [The shared Python runtime](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/e2e/README.md#real-esp32-firmware-with-an-external-mcu)
owns esp-emu, the passive BLE controller, UART1 and the virtual clock. The 3H adapter
`sim/e2e/E2eEmu.py` extends `E2eUpdate.py` and coordinates both processors. Each
quantum (20 ms, 2 ms while a transfer flows) Renode runs for it, the MCU's bytes go to esp-emu's UART1
(`--uart1-tcp`, where esp-emu is the server), esp-emu is granted the same time on its cosim bus
(`--cosim-tcp`, the `wire.py` of the release's source), and its UART1 bytes go back to the MCU. Authenticated
MIIO LAN requests reach the unit through `--net user` and a UDP `hostfwd`; the host sends nothing else.

**What the unit is.** Everything of the unit is synthetic (`sim/e2e/emu/identity.py`): MAC, DID, token, the
common attestation chain, and eFuse BLK3 with a key whose last byte makes Xiaomi's CRC (over MAC, DID, key)
equal IDF's (over the MAC). The chip traits are those of the bedroom unit's, without its identity. The flash
is the manufacturer's layout, 4 MB with `minvs` at 0x3f8000 (`unit.py make-flash`). No manufacturer firmware,
no dump, no real identifier, no key is in the repository or in an artifact: the MCU signing pair and the OTA
key of a run are drawn for it. The real eFuse dump of a unit does not run in esp-emu 1.5.0 (it does not model
CODING_SCHEME 3 or 4), and its record validates under Xiaomi's CRC and not IDF's: the fixture stays.

**The network.** DNS points at 127.0.0.1. The setup assumes no resolver listens on that port.
The boot test uses `restrict=yes`. MCU download tests omit this option to fetch the image through
the gateway from the HTTP server on loopback. Robot records the DNS and restriction settings reported
by esp-emu and the requests received by the server. The UART0 log for each test is saved separately.

With downloads enabled, esp-emu 1.5.0 also starts an mDNS relay. On macOS, the launcher uses
`sandbox-exec` for the emulator process in these tests. It denies binding UDP port 5353 and
limits outgoing connections to loopback. A local run on a busy LAN showed mDNS traffic from
outside the fixture and lost Wi-Fi connections during MCU updates. Running in isolation let
the same binary complete the downgrade and round trip. This does not establish a single cause
for every missed beacon. On Linux, run these tests in an isolated environment, as in the
project's container runners. The launcher does not enforce host-level isolation on Linux.

With the virtual clock claimed, the launcher uses `--batch-size 5000` instructions per emulator
iteration. At the default 50000, local downgrade and round-trip runs intermittently lost the virtual
AP or a LAN reply. This setting leaves the 20 ms and 2 ms time grants unchanged. Traffic from
the host still arrives in host time. The MIIO LAN and UART checks do not exercise Matter
commissioning or CASE.

**Two images.** `tools/e2e-test-image.kconfig` with `sim/e2e/emu/partitions-e2e-test.csv` builds the same sources with the
log statements of every component kept (`CONFIG_THREEH_TEST_LOGGING`) and one application slot of 0x2c0000
bytes, which covers both stock slots; it is a test image, never a deliverable. Scenarios about the MCU and the
UART run on it: the account of what the firmware does is complete. Scenarios about the ESP32's own update, trial
and roll-back need two slots and must use the image of the delivered configuration (reduced logging).

| Scenario | State | Where |
|---|---|---|
| Boot, both processors talk over the UART, `miIO.info` answers, `restrict=yes` | run, passed | `e2e_emu.robot` |
| U1: stock application to this firmware, by `miIO.ota` (stock backup stored, then the app image installed), confirmed by the MCU's own report (`boot` 4) | run, passed | same |
| S1: an image signed with another key is refused (`result` 13); nothing sent to the MCU, nothing erased | run, passed | same |
| Round trip stock, app, stock, app on one unit | run, passed on the test image | same |
| P3: ESP32 restart in the middle of the transfer; the old firmware runs, a repeat succeeds | run, passed | same |
| D1: downgrade to the stock application with the stored backup | run, passed with the fix f75df02; failed on some runs without it | same |
| P1: MCU power cut in the middle of the transfer, then a repeat after 90 s | run, passed with the fix f75df02; failed without it (same cause) | same |
| P2: MCU power cut in the middle of the copy | not applicable in this joined run (the copy is inside the MCU; `e2e_update.robot` covers it) | `e2e_update.robot` |
| ESP32 trial, confirmation, roll-back by BOOT_HEALTH.md; ESP32 downgrade; power cut during an otadata write | missing: need two ESP32 images of the delivered configuration | to do |

**A finding, fixed (`stale-polls`).** The ESP32 verifies the stored image before it hands the UART to the sender,
and for that time the MCU's polls (`get_down`) queue in the UART's input. The sender read each queued poll as a
poll after an offer, sent its three offers at once and ended with `result` 10 before the MCU could answer. Found
by this run; fixed in f75df02 (a poll less than 100 ms after an offer is ignored). With the fix, D1 and P1 pass;
without it D1 failed three runs of three. A repeat of a cut transfer is refused for 90 s (`result` 8), which P1 waits out.

**CI.** `.github/workflows/e2e-emu.yml`: path filters, concurrency with cancelling, started by a pull request
with the label `final-validation` or by hand, no run on a push to main. esp-emu is pinned by version and the
SHA-256 of its archive and the commit of its source, cached on the runner, never updated or piped into a
shell. Bumble is pinned with hashes (`sim/e2e/emu/requirements.txt`).
