# Site plan: Rust/embassy STM32 firmware, Renode CI, multi-device platform

This historical implementation plan dates from 2026-11-11. The team replaced
the proposed binary link on 2026-12-09 with MIIO extensions on service 91
([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md)). See [Progress](PROGRESS.md)
for the implemented features and the remaining work.

The companion ESP32 documentation covers [HARDWARE_EVIDENCE_3H.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/HARDWARE_EVIDENCE_3H.md),
[STOCK_UART_CONTRACT.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/STOCK_UART_CONTRACT.md), [STOCK_UART_GAPS.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/STOCK_UART_GAPS.md),
[MIOT_PROTOCOL.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MIOT_PROTOCOL.md), [OTA.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/OTA.md).

---

## 1. What we are building

1. **New STM32F412RE firmware** for the 3H mainboard (AC-M6-B01), written from scratch in Rust
   on embassy. It owns motor, sensors, interlocks, panel, display and buzzer — the same authority
   the stock MCU has today.
2. **MIIO extensions**: the stock MIIO ASCII grammar with this project's service 91
   ([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md)) when the MCU runs our firmware; plain MIIO for stock MCUs
   and for devices where we have no MCU firmware.
3. **MCU firmware delivery from the ESP32**: the ESP32 installs/updates the STM32 image, then
   arms the extensions with a read of 91:1. If the owner kept the factory STM32 image, the ESP32
   can restore it on demand and stays on plain MIIO.
4. **Simulation-first CI/CD**: Renode simulates the STM32F412 and every accessory (PM sensor,
   T/RH sensor, fan with tachometer, door switch, touch panel, display, LEDs, buzzer). The ESP32
   runs in Espressif QEMU and is wired to Renode over a socket UART. GitHub Actions runs it all.
5. **A platform, not a one-off**: device *profiles* so other ESP32-based Xiaomi devices (robot
   vacuums etc.) build from the same tree, all exposing Matter, each built with or without the
   MIIO extensions. Some will be ESP32-only (no MCU image to simulate); those get a scripted MIIO MCU
   emulator in CI instead of Renode.
6. **An open-source project people star and sponsor**: docs site, screenshots straight from the
   simulator, one-command reproducible builds, honest hardware-safety guidance.

**Owner's product vision (2026-11-11):** one ESP32 build per device. Builds for devices whose MCU we
replace (the ones with an OLED, starting with the 3H) carry the matching MCU firmware as a payload;
builds for the others (robots) carry no MCU firmware and run Matter over MIIO. On the purifier the
ESP32 pushes our MCU firmware (the "v21" line, now in Rust) onto the STM32 and keeps a v17 backup in
a small partition. End state: natively Matter on our open-source build, Xiaomi cloud and Xiaomi app
still supported for control, but **updates only through Matter** (no Xiaomi cloud/app firmware
updates) unless the owner switches back to factory.

**End users are never exposed to the STM32 or SWD** (owner, 2026-11-11). They deal with the ESP32
only; the ESP32 handles the whole STM32 side by itself: first install through the stock updater,
updates and downgrade. SWD is a development tool for us. Product target: no serial cable
either, if Xiaomi's LAN OTA can install our ESP32 image on a stock or uninitialised device (WP-0.7).

**The backup of a unit's stock MCU firmware needs a debug probe** (2026-12-03). The stock
firmware offers no way to read its flash over the UART, and the stock bootloader only receives,
so the only verified way to save the stock MCU image of a unit is an SWD read with a debug
probe on that unit. The probe-free sources of WP-3.5b (a stock image in the ESP32's `mimcu`
partition, Xiaomi's OTA distribution) are unverified. Until one is verified, a way back to the
stock MCU firmware exists only for a unit whose stock image was read with a probe; an install
without it is the "no way back to stock" case of D9.

Non-goals for this plan: touching ESP32 eFuses, secure boot or flash encryption; mains-side
electronics; Xiaomi cloud features beyond what already exists in the C firmware.

## 2. Safety invariants (non-negotiable, every WP inherits them)

The STM32 stays the safety authority. The ESP32 and the network are never required for safety.

| ID | Invariant | Verified by |
|---|---|---|
| S1 | Filter door open (the open *state*, sampled every 5 ms plus the edge) ⇒ fan drive stopped within a bounded time (target ≤ 50 ms; confirm against stock in WP-0.4), whatever the link says. The brake is optional per build variant (`fan-brake`, DRIVERS_DOOR_FAN.md) until the owner's bench test of PC2 (owner decision 2026-11-12). | Renode test with virtual-time assertion; HIL |
| S2 | Fan stall (no FG pulses while PWM above threshold for N s) ⇒ stop, raise fault, bounded retry count, then latch until power cycle or explicit clear. | Renode fan model with stall injection |
| S3 | The app starts correctly with the IWDG off and never enables a watchdog that survives into the stock bootloader (owner decision 2026-11-12). Inside the app, loss of supervisor progress stops the fan clock without CPU help: a one-pulse deadline timer fed only by a completed supervisor pass gates the fan timer (20 ms design constant, SUPERVISOR_DEADLINE.md); panic and CPU faults stop the clock and halt; before the healthy mark of a start they stop the clock and then request a system reset, so that the boot-attempt stage can reach the bootloader's window (owner decision 2026-11-13, FAULT_STOP.md, BOOT_ATTEMPT.md). The frozen output level and both stop variants are unproven until hardware-in-the-loop. | Renode `fault.robot`: lost tick, lost timer interrupts, stalled supervisor, masked interrupts; static ELF gate `xtask faults`; HIL |
| S4 | Link loss ⇒ STM32 keeps running autonomously (panel works, Auto mode works). | Renode test: cut UART |
| S5 | Commands from the ESP32 are *requests*. The supervisor clamps ranges and rate-limits (≤ 2 motor changes/s, as today). | Unit tests in `purifier-core` |
| S6 | An update never leaves the MCU without a way back: images are written only to the staging slot via the stock bootloader, every Rust release proves in Renode that it can still enter update mode, and the ESP32 refuses to send an image whose signature or CRC fails. | Renode power-cut-during-update matrix with the real bootloader. As built (WP-2.1c part 2, UPDATE_ENTRY.md): the update entry and its power-cut points run in the emulator under the unmodified stock bootloader (owner's bundle, local gate), and `update.robot` checks in Renode that the simulation build reaches the entry and writes only the flag byte; the ESP32 side does not exist yet |
| S7 | Unknown hardware parameter ⇒ refuse to drive the motor (fail safe), never guess. | Code review rule + test |
| S8 | No tool in this repo programs option bytes (RDP/WRP/BOR), eFuses, or mass-erases anything without an explicit, typed owner confirmation; agents never run these against hardware. | Review gate |
| S9 | Sectors 0–1 (the stock bootloader) are never erased or written by our firmware or tools. In sector 2 only the stock flag protocol is allowed: erase the sector, program the one flag byte (owner decision 2026-11-12). The EEPROM stays layout-compatible with v17, so a downgrade to v17 stays possible. | Renode test with the real bootloader; EEPROM schema tests |
| S10 | The STM32 never handles commissioning secrets or keys beyond displaying a QR/manual code for an open window. Pairing codes are only sent to an MCU that proved in the current session (an answer to the read of 91:1 since its last restart) that it runs our firmware; stock v17 logs unknown command arguments. | ESP unit tests; review rule |
| S11 | Nothing is uploaded to any cloud except through an explicit allowlist; agents never push to `main`, flash hardware or publish without the owner. | Review gate |

Any WP that changes motor, interlock, watchdog or bootloader code needs **two independent
reviews, one from a different model family** (e.g. an OpenAI/Codex reviewer), plus the Renode
safety suite green.

## 3. Gate 0: what we know, and what is still open

The owner already did most of the hardware groundwork locally (not on GitHub, by design: the
stock images and analyses are Xiaomi's content and stay private). The agents get read access to
that local material through the owner; nothing from it is committed here except our own
conclusions in our own words.

**Known (owner's local analysis, 2026-11-11):**

| Fact | Evidence (local) |
|---|---|
| STM32F412, device ID 0x441, rev C, 512 KiB; SWD readable (no readout protection blocking reads) | CubeProgrammer reads |
| Stock MCU firmware **v17**, verified: both application slots pass the bootloader's own CRC (`0x27DA3CB1`), a 5-read majority vote equals the 25 kHz dump, a fresh read matches byte for byte | `Exports/stm32fw/DOCUMENTATIE_STM32_AS_IS.md` §14, `analysis/v21-rollback/` |
| Flash layout: stock bootloader `0x08000000–0x08005FFF`; mode flag byte at `0x08008000`; primary app slot `0x0800C000` (512 B header: CRC-32 + length, vectors at `+0x200`); secondary/staging slot `0x08040000`, copied over the primary by the bootloader when the headers differ and the secondary is valid | same, §3–5 |
| Stock update path: `get_down` → `update_fw` → `result "ready"`, then XMODEM-CRC **128-byte** blocks into the staging slot. 1 KiB STX blocks are broken in the receiver; the block-255→0 wrap NAKs a duplicate (ambiguous) | `analysis/v21-updater-research/` (Unicorn run of the original receiver), ESP-side `stm32_update_sender` already drafted locally |
| External EEPROM **FT24C64A** (8 KiB) on I2C1 PB6/PB7, address 0x50; two identical reads captured. v17 rewrites motor-speed fields if the EEPROM version differs | `analysis/eeprom-loader/`, `analysis/eeprom-content/` |
| Display: SSD1327-like **4-bit grayscale, 128×96** logical area, SPI2 (PB13 SCK, PB15 MOSI, PB14 D/C); pre-rendered digit glyphs in 5 sizes. **Not SSD1306.** | `analysis/OLED_ADDRESSING.md` |
| Other parts named in v17: Sensirion SHT T/RH, PM laser sensor (UART), MFRC-family RFID reader for the filter tag, motor + door logic, RTOS threads | strings + Ghidra, `analysis/uart-independent/UART_EVIDENTA.md` |
| v17 UART surface: 23 SET keys, actions 8:1/8:2, dynamic GET list | `docs/STM32_PARITY_AUDIT.md` (local, uncommitted) |

**Still open:**

| Unknown | Why it matters | Resolved in |
|---|---|---|
| Rest of the pin map (motor PWM/BRK/FG, door, PM UART, touch I²C, RGB, buzzer, RFID bus, which USART faces ESP IO16/17) | BSP | WP-0.3, mostly by static analysis of v17 init code |
| ~~Bootloader entry/recovery~~ **Answered by WP-0.5 (2026-11-12), see `STOCK_BOOTLOADER.md`:** before hand-off the flag alone selects update mode; with flag 0 the bootloader opens **no** window by itself (an app that returns from its entry reaches the update loop, §5.1); a CRC-bad primary without a valid, different staging image is erased in an endless reset loop. Still open there: the app-side trigger chain (Q1), option bytes (Q3) | A broken Rust app that cannot set the flag needs SWD → D3 applies | WP-0.5 done; Q1–Q9 in that document |
| EEPROM field semantics (calibration, filter counters, identity, version) | Our firmware must stay compatible so a downgrade to v17 works | WP-0.6 |
| Stock behaviour timings (door-to-stop, stall handling, panel gestures, auto curve) | Parity | WP-0.4 |
| RFID filter authentication | Filter life parity; the password scheme is public and kept in the repository (owner decision 2026-12-04) | WP-0.6 |

**Hard stop:** nothing writes to the STM32 or the EEPROM until WP-0.5 has documented the
bootloader's entry and recovery paths, and the v17 slot image + EEPROM backup are held by the owner.

## 4. Target architecture

### 4.1 Repository layout (monorepo, in this repo)

```
/                         existing ESP-IDF project (unchanged location for now)
├─ main/, components/     ESP32 C/C++ firmware (gets the transport/profile refactor, Phase 3)
├─ profiles/              device profiles (yaml) → generated C tables + Rust consts
│   ├─ zhimi.airpurifier.mb3/
│   └─ <robot model>/
├─ mcu/                   Rust workspace (no_std unless noted)
│   ├─ rust-toolchain.toml, Cargo.toml, .cargo/config.toml, memory.x per board
│   ├─ crates/purifier-core    pure control logic, host-testable
│   ├─ crates/drivers/*        pms (UART), th-sensor (I2C), fan (PWM+capture), panel, display, buzzer
│   ├─ crates/ui               embedded-graphics screens + QR rendering
│   ├─ boards/board-3h         BSP: pins, clocks, peripheral bring-up
│   ├─ apps/app-3h             embassy binary
│   ├─ apps/boot-3h            (option B only) embassy-boot stage
│   └─ xtask/                  build, sign, size budget, renode run, vectors (std)
├─ sim/
│   ├─ renode/platforms/       ac-m6-b01.repl (stm32f412 + board wiring)
│   ├─ renode/models/          C# accessory models (PMS, T/RH, fan, panel, display, door)
│   ├─ renode/tests/           Robot Framework suites
│   ├─ qemu/                   Espressif QEMU launch + socket bridge
│   └─ miio-mcu-emu/           Python stock-MCU emulator (MIIO ASCII) from captured traces
└─ docs/ (mdBook source later)
```

Rename the GitHub repo (e.g. to a neutral platform name) only after Phase 5 proves a second
device; renames break links and stars carry over anyway (decision D4).

### 4.2 STM32 firmware

- **Target**: STM32F412RET6, Cortex-M4F, 512 KiB flash, 256 KiB RAM, `thumbv7em-none-eabihf`.
- **Runtime**: embassy executor (thread mode) for normal tasks plus one `InterruptExecutor` at
  high priority for the safety supervisor and fan loop, so a busy UI can never delay S1/S2.
- **Tasks**: `link_rx`, `link_tx`, `pm_sensor`, `th_sensor`, `fan_ctrl`, `supervisor`
  (high prio), `panel_input`, `ui`, `buzzer`, `persist`, `wdg`. Communication via
  `embassy-sync` channels/watch; no shared mutable state outside them.
- **`purifier-core`** is pure: inputs (sensor readings, panel events, link commands, time) →
  outputs (motor setpoint, UI model, reports, faults). Auto-mode curve, filter-hours accounting,
  child lock, sleep mode, clamps and rate limits live here and are tested on the host with
  proptest. Hardware crates stay thin.
- **Display**: a small async SSD1327-style driver of our own (4 bpp, 128×96 window over SPI2 + DMA;
  the `ssd1306` crate from the brief does not fit this panel, and the existing `ssd1327` crate is
  unmaintained since 2020) + `embedded-graphics`; QR codes
  rendered on-device with `qrcodegen-no-heap` (the `qrcodegen` crate the brief named needs an
  allocator). The ESP32 sends the Matter onboarding payload (`MT:...`) and manual code; the MCU
  shows them only while a commissioning window is open, never persists them. The owner's local v21
  research (pairing-screen contract, fault-overlay arbitration, the "unobserved MCU reset" problem)
  carries over: after a reset the MCU sends its identity lines again, the ESP32 probes it and
  sends the code again, a disarmed MCU wipes the code, and a fault screen always pre-empts the
  QR ([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md), sections 2 and 4).
- **Logging**: `defmt` + `defmt-rtt` on hardware via `probe-rs`. In Renode, RTT has no host
  reader, so the sim build selects a different defmt global logger (decided in WP-1.4).
- **Flash map: keep the stock bootloader** (option A, **decided by the owner on 2026-11-11, D1**). The stock bootloader in
  sectors 0–2 is never erased by any of our flows; it plays the role of an unbrickable ROM
  loader. Our Rust app is packaged exactly like a stock app slot image:

| Sector(s) | Address | Size | Use |
|---|---|---|---|
| 0–1 | 0x0800_0000 | 32 KiB | **stock bootloader, untouched** |
| 2 | 0x0800_8000 | 16 KiB | stock mode flag (byte at `0x08008000`), untouched by us except through the stock-defined update entry |
| 3–5 | 0x0800_C000 | 208 KiB | primary slot: 512 B header (CRC-32, length) + app linked at `0x0800_C200` |
| 6–7 | 0x0804_0000 | 256 KiB | staging slot (stock format; the bootloader copies it to primary) |

  Persistent data lives in the FT24C64A EEPROM, layout-compatible with v17 (§2 S9).
  Budget: app ≤ 180 KiB release build, enforced by `xtask size`.

  **Option B** (only if we later want signature checks *on the MCU* and automatic rollback):
  chain an embassy-boot stage inside the primary slot. It costs flash and complexity and is not
  needed for v1, because the ESP32 verifies signatures before it sends anything. Decision D2.

### 4.3 ESP32 ⇄ STM32 link

The binary link first planned here was replaced on 2026-12-09 by the MIIO extensions on service 91
([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md)): the stock grammar, a probe of 91:1, and new properties and
events of service 91. Its section is removed.

### 4.4 ESP32 side

- Introduce a `device_transport` interface (start, submit command, telemetry/event callbacks,
  firmware-update ops). Today's `miot_*` code stays the transport and gains the extensions of
  service 91 (as built: `mcu_link_*` in front of it, `main/miot_ext.c`). The Matter layer talks only to a typed device model, never to a wire format.
- **Product selection is designed fresh.** The owner's unpushed Grok branch
  `feat/multi-product-targets` (`PRODUCT_TARGET=<id>`, catalog, per-product map/runtime files) is kept
  **as an idea only**: no merge or cherry-pick (owner decision, 2026-11-11). The profile system below
  reimplements the idea and adds what it lacked: the transport switch and the MCU-payload flag.
- **Profiles**: `profiles/<model>/profile.yaml` declares model id, Matter device types and
  endpoints, supported transports, the MIIO siid/piid map, the service-91 capabilities, UART pins and
  whether an MCU firmware exists. A Python generator turns it into C tables at build time
  (`idf.py -DDEVICE_PROFILE=zhimi.airpurifier.mb3 build`). The existing mb3 mapping is migrated
  first with zero behaviour change.
- **Superseded in part, 2026-11-29.** The ESP32 keeps the manufacturer's partition table and is
  never flashed by cable ([../DECISIONS.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/DECISIONS.md), [../STORAGE_MAP.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/STORAGE_MAP.md)).
  The new partition table below, `mcu_bak` as a partition of it, the migration rules and the
  layout migrator (WP-3.9) no longer apply as written; the application slot is 0x160000 bytes and
  the map reserves the stock `mimcu` partition (1 MiB) for MCU images. This section has not been
  re-planned on that basis.
- **MCU payload and v17 backup (flash budget, measured 2026-11-11)**. ESP32 flash is 4 MiB.
  Today's app is ~1.69 MB without MCU payload; the dev build with the raw 211 KB v21 payload is
  1,900,532 B in a 0x1E0000 (1,966,080 B) slot, i.e. ~64 KiB left. The v17 slot image (205,316 B)
  compresses to 114 KB with zlib -9 and 98 KB with xz.
  - **Rust MCU image: embedded in the ESP app, deflate-compressed** (the ESP32 ROM already has a
    `tinfl` inflater, so decompression costs no code). Expect 100–150 KB raw → roughly 60–90 KB
    embedded. The MCU therefore always updates together with the ESP app through Matter OTA, and
    the app enforces "ESP build N ⇒ MCU build N".
  - **v17 backup: separate `mcu_bak` partition, 128 KiB** (compressed v17 slot ~114 KB + EEPROM
    8 KiB + manifest). Device-private, written at provisioning time, never part of a release
    artifact (Xiaomi content).
  - **New partition table** (one-time serial flash, which the first install needs anyway):

| Name | Offset | Size | Note |
|---|---|---|---|
| nvs, otadata, phy_init, fctry | 0x9000–0x1FFFF | unchanged | |
| ota_0 | 0x020000 | 0x1D0000 (1,900,544 B) | was 0x1E0000; app + compressed Rust payload ≈ 1.78 MB ⇒ ~120 KB headroom |
| ota_1 | 0x1F0000 | 0x1D0000 | |
| coredump | 0x3C0000 | 0x10000 | |
| mcu_bak | 0x3D0000 | 0x20000 | compressed v17 slot + EEPROM backup |
| (spare) | 0x3F0000 | 0x8000 | |
| minvs | 0x3F8000 | 0x4000 | **stock Xiaomi identity, kept in place, never written** |
| (spare) | 0x3FC000 | 0x4000 | |

  Why not drop `coredump` too: app partitions are 64 KiB aligned and `minvs` is fixed at 0x3F8000,
  so 0x20000–0x3F8000 minus a 128 KiB `mcu_bak` gives at most two 0x1D0000 slots with or without
  `coredump`; removing it only frees spare space. The stock `test` and `mimcu` (1 MiB, ~5× the
  205 KB MCU slot image) partitions are not carried over; `mcu_bak` replaces `mimcu` at 128 KiB.
  **Stock ESP32 table (verified 2026-11-11 from the owner's stock boot log, identical to the
  analysed dump):** nvs 0x9000/0x4000, otadata 0xD000/0x2000, phy_init 0xF000/0x1000, miio_fw1
  0x10000/0x160000, miio_fw2 0x170000/0x160000, test 0x2D0000/0x13000, **mimcu** (data, subtype
  0xFD) 0x2E3000/0x100000, coredump 0x3E3000/0x10000, **minvs** (data, subtype 0xFE)
  0x3F8000/0x4000. Migration rules: `minvs` stays at the same address untouched; Xiaomi identity in
  stock `nvs` is imported into `fctry` before `nvs` is reformatted (existing provisioning tooling);
  `mimcu` is copied out before `ota_1` overwrites it (WP-0.7 item 3); our app (~1.8 MB) does not fit
  a stock 0x160000 slot, so a no-cable install needs a small migrator image (WP-3.9).
  The raw (uncompressed) v21 payload of today's dev build would no longer fit; it must be compressed.
  If the Matter app grows past the headroom, the fallback is fetching the MCU image on demand into
  the inactive OTA slot (previous revision of this plan).
  - Image verification (ed25519 + CRC) completes on the ESP **before the first XMODEM block**,
    because the stock bootloader copies any CRC-valid staging image on the next boot.

### 4.5 First install, updates, factory restore

All three flows use the **stock bootloader's own update path** (`update_fw` + 128-byte
XMODEM-CRC into the staging slot), so none of them erases sectors 0–2 and none has a brick window
on the bootloader. The ESP32 sender is the locally drafted `stm32_update_sender`, finished and
qualified in WP-3.4.

| Flow | Path | Notes |
|---|---|---|
| First install (v17 → Rust) | ESP32 sends `update_fw` while v17 runs, streams the signed Rust slot image, after `mcu_bak` holds a valid stock image (WP-3.5b) | The install itself needs no probe; the stock backup in `mcu_bak` does, until a probe-free source is verified (§2, WP-3.5b) |
| Update (Rust → Rust) | ESP32 sends `update_fw` as to v17; the Rust app enters the stock-compatible update mode (same flag/entry as v17), the ESP32 streams via XMODEM | The app must implement that entry exactly; tested in Renode against the *real* stock bootloader binary (loaded from the owner's local dump at test time, never committed) |
| Factory restore (Rust → v17) | Owner-held v17 slot image (hash pinned) + EEPROM backup → same path; afterwards the probe of 91:1 fails and the ESP32 stays on plain MIIO | EEPROM restored only after explicit confirmation (identity/counters may have changed since the backup) |
| Broken app recovery | If WP-0.5 finds a bootloader update window without a working app, the ESP32 uses it; otherwise SWD | Decision D3 if no window exists |

Signatures: the stock bootloader only checks CRC-32. Authenticity is therefore enforced on the
ESP32 (ed25519 over the slot image, key in the `firmware-release` environment) before sending.
The ESP32 keeps an 8 KiB EEPROM backup and the last known-good MCU image hash.

### 4.6 Simulation and CI

| Level | What runs | When |
|---|---|---|
| L0 | Host tests: Rust `cargo test` on core/proto crates, proptest, existing C host tests, golden vectors on both sides | every PR |
| L1 | **Renode**: `stm32f412.repl` (ships with Renode, includes F4 flash controller, RCC, IWDG, DMA, I2C, SPI, USART, EXTI) + our board file + C# accessory models; a Python/Robot "ESP stub" speaks MIIO with service 91 on the UART socket | every PR |
| L2 | **Co-simulation**: Espressif QEMU (`qemu-system-xtensa -M esp32`) runs the real ESP32 firmware in a `sim` build (OpenCores Ethernet instead of Wi-Fi, no BLE); its UART1 is bridged to Renode's USART; `chip-tool pairing onnetwork` commissions it over IP | nightly + `ci:cosim` label |
| L2-MIIO | Same QEMU ESP32 against `sim/miio-mcu-emu` (scripted stock MCU from captured traces) — this is how ESP32-only devices are tested | every PR (fast), nightly (long) |
| L3 | HIL on the owner's bench (manual checklist, optional self-hosted runner later) | before releases |

L1 exists: `sim/renode` runs the firmware with our own C# models, an SSD1327 model among them
(`sim/renode/models`). The custom Unicorn Thumb harnesses of the stock-firmware archaeology stay.
Renode does **not** emulate the ESP32 (it only ships a generic Xtensa sample platform), and no
emulator does ESP32 Wi-Fi/BLE. That is why the ESP32 runs in QEMU over Ethernet and BLE
commissioning stays a HIL item. Renode virtual time vs QEMU wall time: L1 asserts timing in
virtual time; L2 only asserts protocol behaviour with generous timeouts.

Display model dumps the framebuffer to PNG: golden-image tests for screens, and the same PNGs
feed the README and docs (free marketing).

Workflows: `rust.yml` (fmt, clippy -D warnings, tests, thumbv7em build, size budget,
cargo-deny, cargo-audit), `renode.yml`, `cosim.yml`, existing `build.yml` extended to a profile
matrix, `fuzz.yml` (nightly), `release.yml` (ESP32 OTA + signed STM32 image + manifest + SBOM +
checksums; STM32 signing key lives in the `firmware-release` environment like the ESP32 key),
`docs.yml` (mdBook → GitHub Pages).

### 4.7 Extensibility to other devices

Three device classes, one tree:

| Class | MCU side | Transport | CI |
|---|---|---|---|
| A | Our Rust MCU firmware (3H first) | MIIO with the service-91 extensions (plain MIIO for stock fallback) | L0–L2 with Renode |
| B | Stock MCU we do not replace | MIIO ASCII | L0, L2-MIIO with the emulator |
| C | ESP32 is the whole device | none | L0, QEMU only |

Robot vacuums map to the Matter Robotic Vacuum Cleaner device type (RVC Run Mode, RVC Clean
Mode, RVC Operational State). Adding a device = a profile + a device model + optional MCU crate
+ sim assets; no edits to the transport or Matter core. The owner's Grok draft for robot
extensibility is folded into Phase 5 once its brief arrives.

## 5. Dependency set (verified against crates.io on 2026-11-11)

The brief's pins are from early 2025; current releases moved on. Start on current versions and
pin exact versions in `Cargo.lock`.

| Crate | Brief | Current stable | Use |
|---|---|---|---|
| embassy-stm32 | 0.2 | 0.6.0 | features `stm32f412re`, `time-driver-any`, `exti`, `memory-x`, `defmt` all exist in 0.6.0 |
| embassy-executor | 0.7 | 0.10.0 | `arch-cortex-m`, `executor-thread`, `executor-interrupt`, `defmt` |
| embassy-time | 0.4 | 0.5.1 | `defmt`, `defmt-timestamp-uptime` |
| embassy-sync | – | 0.8.0 | channels/watch |
| embassy-boot / -stm32 | – | 0.7.0 / 0.8.0 | option B only |
| ssd1306 | 0.9 async | 0.10.0 | **not used**: the panel is SSD1327-like 4 bpp; own small driver |
| embedded-graphics | 0.8 | 0.8.2 | |
| qrcodegen | 1.8 | use **qrcodegen-no-heap 1.8.1** | no allocator needed |
| postcard | 1.1 | 1.1.3 | |
| cobs | 0.3 | 0.5.1 | |
| defmt / defmt-rtt / panic-probe | 0.3 / 0.4 / 0.3 | 1.2.0 / 1.3.1 / 1.0.0 | |
| postcard-schema | – | 0.2.5 | optional: schema hash in `Hello` |
| embedded-hal-async | – | 1.0.0 | driver traits |
| eeprom24x | – | 0.7.2 | FT24C64A (check async support, else thin own driver) |
| mfrc522 | – | 0.8.0 | filter RFID, if WP-0.3 confirms the part |
| pmsx003 | – | 1.0.0 | PM sensor, if the frame format matches |

WP-1.1 re-checks these the day it starts and records the exact set.

## 6. Work breakdown

Sizes: **S** ≈ one focused PR (< 400 changed lines), **M** ≈ 1–2 PRs, **L** = split further by
the orchestrator before dispatch. Tier: **W** = cheap worker, **W+R** = cheap worker + independent
reviewer from another model family, **O** = orchestrator does it itself (design/integration),
**H** = owner at the bench (agents only prepare material).

### Phase 0 — Close the remaining gaps (mostly static analysis on the owner's local material)

**WP-0.0 Land the Codex work** (S, owner + O)
Codex's ~60 uncommitted files on local `main` (display controller, parity audit,
`stm32_update_sender`, payload tools) go onto their own branch and into a PR with host tests and the
firmware build green. Xiaomi binaries and dumps stay local. The Grok branch is not merged (idea only).
Accept: PR merged; `run-host-tests.sh` and `build-firmware.sh` pass.

**WP-0.1 Local-evidence access for agents** (S, O)
A private, read-only bundle (not in git) with the v17 dump, EEPROM capture, Ghidra project and
analysis notes, mounted into the orchestrator sandbox. Accept: CI never needs it; tests that use
the real bootloader are skipped with a clear message when it is absent.

**WP-0.3 Pin map from v17 init code** (M, W+R)
Deliverable: `docs/rust-rewrite/PINMAP_AC-M6-B01.md` — every pin and peripheral (GPIO/AF/
timer/DMA) recovered from v17's MSP init, cross-checked against the board photos. Accept: each
row tagged [C]/[V] with an address reference; motor/door rows need two independent agreeing
sources before a driver WP may use them.

**WP-0.4 Stock behaviour capture** (M, owner + W)
Timestamped UART captures (5-step plan in STOCK_UART_GAPS) plus door/stall/auto-curve timing;
converted into replayable traces under `sim/miio-mcu-emu/traces/`.
Accept: S1/S2 targets set from measurements; emulator replays cold boot, panel control, idle.

**WP-0.5 Bootloader entry and recovery** (M, W+R, safety)
Extend the Unicorn harness to the full bootloader: flag semantics, behaviour with a bad primary,
timeouts, whether an update can start without a working app. Run the original bootloader in
Renode too (WP-1.4) with a synthetic app.
(A "microloader" that reads v17 back after a stock-path install was considered and dropped on
2026-11-11: the staging→primary copy overwrites the start of v17 in both slots before our code runs.)
**Result (2026-11-12):** `STOCK_BOOTLOADER.md` + `sim/stock-bootloader` (Unicorn harness, 86 tests). The Renode run of the
stock bootloader was not done (Q8 there). Findings that touch this plan and need the owner:
(1) the bootloader opens no window by itself with flag 0 → D3 applies as decided; but an app that restores VTOR and the SysTick
interrupt and *returns* from its entry gets the full window without writing flash (§5.1 there) — a candidate recovery stage for WP-2.1;
(2) S9 as worded cannot hold for sector 2: entering update mode erases it and programs the flag byte (stock app and bootloader both do);
(3) S3 "IWDG on in bootloader" cannot hold: the stock bootloader never starts or feeds a watchdog;
(4) D1's "no brick window" is true for power cuts between flash operations with a good image, **not** for an image that is
CRC-invalid, longer than `0x34000`, or CRC-valid but broken;
(5) WP-2.1 constraints: image ≤ `0x34000` bytes, non-zero CRC, 128-byte XMODEM-CRC only, one transfer per bootloader session,
app sets its own MSP and cleans NVIC/peripherals.
Accept: `docs/rust-rewrite/STOCK_BOOTLOADER.md` with a state diagram; every claim tied to an
address or an emulator test; open questions listed, not guessed.

**WP-0.6 EEPROM layout** (M, W+R)
Field map of the 8 KiB EEPROM (identity, calibration, counters, version, RFID-related data), and
how v17 initialises/migrates it. Accept: a typed Rust schema with round-trip tests against the
captured image (test runs only where the private bundle exists); fields we do not understand are
preserved byte for byte.

**WP-0.7 Xiaomi LAN OTA and MCU image distribution** (M, W, research only)
(1) Can the stock ESP32 firmware install an image pushed over LAN (with the device token, or on an
uninitialised device), and does it check signatures? If yes, users can install our ESP32
firmware without a serial cable. (2) Does Xiaomi's OTA service hand out the stock MCU image for
`zhimi.airpurifier.mb3` (the stock ESP had a `mimcu` partition for this), from which endpoint, with
what integrity data, and does an MCU image fetched that way match the slot format of v17?
(3) **Candidate backup source on the ESP32 itself**: the stock ESP32 partition table has a `mimcu`
partition (0x2E3000, 1 MiB) meant for MCU firmware, and the owner's stock boot log lists it.
*Verified*: in the one analysed stock dump (`ESP-32FW.bin`, SHA-256 `65c0e361…`) it is entirely
`0xFF`. *Not verified*: whether it gets populated during or after a Xiaomi MCU OTA, whether other
units or a fresh read of the owner's device hold an image there, and in what format. If some units
carry it, the first install copies it (hash and slot CRC checked) into `mcu_bak` **before** the
partition table changes, and that becomes the preferred backup source ahead of the download. Check
read-only on the owner's device (`esptool read_flash` of that range only; no writes).
Accept: `docs/rust-rewrite/XIAOMI_OTA_RESEARCH.md` with sources (python-miio and similar projects,
our own stock-ESP analysis), what was observed vs inferred, and no Xiaomi binaries committed. No
writes to any device.

### Phase 1 — Foundations (can start in parallel with Phase 0)

**WP-1.1 Rust workspace and toolchain** (S, W)
Workspace skeleton per §4.1, `rust-toolchain.toml`, `.cargo/config.toml` (probe-rs runner),
`memory.x` for the §4.2 map, `xtask` with `build`, `size`, `fmt`, `vectors`.
Accept: `cargo xtask build` produces app + bootloader ELFs for thumbv7em; `cargo test` runs
host crates; versions table in §5 re-verified and recorded.

**WP-1.2, WP-1.3** (the binary link's protocol crate and its C binding for ESP-IDF): retired with
that link on 2026-12-09; the link is [MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md).

**WP-1.4 Renode platform bring-up** (M, W)
`sim/renode/platforms/ac-m6-b01.repl` on top of Renode's `stm32f412.repl`; an embassy "hello"
app that boots, runs the time driver, toggles a GPIO, and logs; choose the sim defmt transport.
Accept: `renode-test sim/renode/tests/smoke.robot` passes locally and in `renode.yml`; RCC/PLL
init does not hang (if it does, document the Renode patch or clock config used).

**WP-1.5 CI skeleton** (S, W)
`rust.yml` + `renode.yml` with caching; required checks updated; Conventional Commits kept.
Accept: green on a no-op PR in < 15 min.

### Phase 2 — STM32 firmware (needs WP-0.3 for real pins; uses placeholders behind a feature until then)

**WP-2.1 Stock-compatible image format and update entry** (M, W+R, safety)
`xtask pack`: slot header (CRC-32 as the stock bootloader computes it, length), vectors at
`0x0800C200`; the app's update entry identical to v17's. Accept: in Renode, the *real* stock
bootloader boots our image, accepts an XMODEM update into staging, copies it, and boots v17 again
from the factory slot image (tests use the private bundle; CI uses a clean-room bootloader stub
built from WP-0.5's spec). Optional embassy-boot chain (option B) only if D2 says so.

**WP-2.2 BSP `board-3h`** (S, W) — pins, clocks (HSE/PLL per WP-0.3), peripheral constructors.
Accept: compiles with real pin map; every pin traceable to PINMAP doc row.

**WP-2.3 `purifier-core`** (L → split: modes/auto curve; filter accounting; supervisor & clamps) (W+R, safety)
Accept: host tests + proptest for S1, S2, S4, S5, S7; 90 % line coverage; no hardware types.

**WP-2.4 Drivers** (L → one WP per driver: PM sensor UART, T/RH I2C, fan PWM+FG capture, panel
touch, display, RGB/buzzer, door EXTI) (S each, W)
Accept per driver: async API, host-tested parser where applicable, Renode test against the
matching model (Phase 4 can lag one PR behind with a minimal model in the same PR).

**WP-2.5 App `app-3h`** (M, O + W)
Task graph from §4.2, interrupt executor for supervisor/fan, link tasks on the MIIO device crate,
persistence A/B records, self-test then `mark_booted`.
Accept: Renode end-to-end: boot → probe of 91:1 → reports; S1–S5 assertions pass; release size
≤ 120 KiB; stack high-water marks reported by `xtask`.

**WP-2.6 UI and QR** (M, W)
Screens (PM value, mode, fan level, filter, Wi-Fi/Matter state, fault), QR via qrcodegen-no-heap.
Accept: golden PNGs from the Renode display model; a QR decoder in CI reads the rendered `MT:` code.

### Phase 3 — ESP32 integration

**WP-3.1 Transport interface** (M, W+R) — extract `device_transport`; MIIO moves behind it.
Accept: zero behaviour change; all existing host tests and firmware verification pass unchanged.

**WP-3.2, WP-3.3** (a second transport and the switch between the two): retired with the binary
link on 2026-12-09. The extensions are a build option on top of MIIO, `CONFIG_MCU_MIIO_EXT`
([BUILD_TARGETS.md](BUILD_TARGETS.md)), and are armed at run time by the read of 91:1.

**WP-3.4 MCU updater on ESP32** (M, W+R, safety)
Finish the local `stm32_update_sender` (128-byte XMODEM-CRC, no guessing past ambiguous NAKs):
stage in the inactive ESP OTA slot under a maintenance lease, verify ed25519, enter update mode
(`update_fw` on v17 and on Rust alike), drain stale bytes, stream, read back version via
`mcu_version` and 91:4/91:5, probe again after reboot.
Accept: co-sim update from v1 to v2 and rollback when v2 never marks booted; interrupted
transfer resumes or aborts cleanly; ESP32 Matter OTA still works afterwards.

**WP-3.5 Signed MCU release artifacts** (S, W) — `xtask sign`, manifest (version, sha256, min
proto, board_id), `release.yml` integration, key in `firmware-release` environment.
Accept: release dry-run produces verifiable artifacts; missing key fails closed.

**WP-3.5b Stock MCU backup** (M, O + W+R)
The aim is a backup without SWD; today only an SWD read with a debug probe is verified (§2). We
never redistribute Xiaomi code. What goes into `mcu_bak`:
- **MCU app image**: first choice, a stock image already present in the ESP32's own `mimcu`
  partition, copied before the partition table changes (WP-0.7 item 3, unverified). Otherwise the
  ESP32 downloads the *official* stock MCU image from Xiaomi's own OTA
  distribution (found in WP-0.7), checks Xiaomi's published hash and the stock slot header CRC, and
  stores it compressed. The download happens on the user's device from Xiaomi's servers.
- **EEPROM**: the first boot of our MCU firmware reads all 8 KiB before writing anything and sends it
  to the ESP32 over the MCU link; nothing is written to the EEPROM until the ESP32 acknowledges the backup.
- **A probe read of the unit** (SWD), packed into a slot image: the only source verified so far.
The install flow refuses to proceed while `mcu_bak` lacks a valid MCU image, unless the user
explicitly accepts "no way back to stock" (D9, decided). The confirmation must also say that Matter
over MIIO, which keeps the stock STM32 firmware, is the alternative; the same text goes in the README.
Accept: Renode end to end with the real bootloader: download (mocked server) → backup → install →
EEPROM backup → restore; the refusal path is tested.

**WP-3.9 ESP32 layout migrator** (M, O + W+R, safety) — only if WP-0.7 finds a LAN OTA path.
A small ESP32 image (≤ 0x160000) installed through the stock updater that saves `mimcu` (if
populated) and the stock identity, writes our partition table, keeps `minvs`, and installs the
full app. Power loss while the table is rewritten can leave the ESP32 unbootable until a serial
reflash, so the rewrite is one sector write with a verified backup of the old table, and the
risk is shown before starting. Accept: QEMU test with the stock layout image built synthetically
(no Xiaomi binaries), power cut at every step documented.

**WP-3.6 Factory restore** (M, O + W+R, safety)
Owner-held v17 slot image (hash pinned) + EEPROM backup → same update path; EEPROM restore
behind a typed confirmation. Accept: in Renode with the real bootloader, Rust → v17 → Rust round
trip; the ESP32 stays on plain MIIO after the downgrade (against the emulator) and arms the
extensions after re-upgrade.

**WP-3.7 Commissioning QR handoff** (S, W) — ESP32 sends the pairing code (91:20) with the window state.
Accept: co-sim shows the QR golden image while the window is open and clears it after.

**WP-3.8 Supersede the v21 binary patch** (S, O) — record which parts of the local v21 work
(pairing-screen contract, fault overlay rules, display controller gating) move into the MIIO
extensions and the Rust UI, and retire the binary-patch route once WP-2.6 and WP-3.7 pass.

### Phase 4 — Simulation depth

**WP-4.1 Accessory models** (L → one per model: PMS, T/RH, fan+FG+stall, door, touch panel,
display→PNG, RGB/buzzer) (S each, W)
Accept: each model scriptable from Robot (set PM value, open door, stall fan, press key).

**WP-4.2 Safety suite** (M, W+R) — S1–S7 as Robot tests with virtual-time bounds.
Accept: deliberately broken builds (door ignored, watchdog fed unconditionally) fail the suite.

**WP-4.3 Co-simulation harness** (M, O + W) — QEMU ESP32 `sim` build (openeth), socket bridge to
Renode, chip-tool on-network commissioning, `cosim.yml`.
Accept: nightly job commissions, toggles power, reads PM2.5 end to end; logs and PNGs uploaded.

**WP-4.4 MIIO MCU emulator** (M, W) — Python, driven by WP-0.4 traces, scriptable faults.
Accept: current C firmware's MIIO path passes against it in QEMU.

### Phase 5 — Platform

**WP-5.1 Profile schema + generator** (M, O + W) — yaml profiles (Matter types, transport,
`mcu_payload: yes/no`, sim assets) with C/Rust codegen, written fresh (Grok's draft as inspiration).
Accept: the mb3 profile reproduces today's mapping byte for byte (diff test); a robot profile builds
with no MCU payload.

**WP-5.2 Second device proof** (L, O + W) — one ESP32-based robot from the owner's list (class B
or C), Matter RVC device types, MIIO emulator traces.
Accept: builds from the same tree with `DEVICE_PROFILE=<robot>`; L2-MIIO tests green.

**WP-5.3 "Add a device" guide** (S, W) — step-by-step with the robot as worked example.

### Phase 6 — Release and community

**WP-6.1 Docs site** (M, W) — mdBook: overview, supported devices, flashing (with the safety
warnings), architecture, protocol, simulation, contributing.
**WP-6.2 README overhaul** (S, O) — include the D9 note (installing our MCU firmware without a stock backup is one-way; Matter over MIIO keeps the stock STM32 firmware); hero image from sim PNGs, feature matrix, "works with"
ecosystems, honest status badges (sim green ≠ hardware qualified).
**WP-6.3 Contributor experience** (S, W) — devcontainer/Nix or a single `make sim`, good-first-issue
labels, issue forms per device, CODE_OF_CONDUCT, SECURITY.md.
**WP-6.4 Sponsorship** (S, W) — `FUNDING.yml` (GitHub Sponsors €5 tier and others), sponsor
section in README and docs, per-device "help us get hardware" bounties.
**WP-6.5 Launch** (S, O + owner) — release notes, demo video/GIF from co-sim, posts (Home
Assistant forum thread already linked in HARDWARE_EVIDENCE_3H, r/homeassistant, Matter
communities). Owner approves every external post.

## 7. Parallel lanes

```
Lane A (gaps):           0.0 → 0.1 → 0.3 / 0.5 / 0.6 (parallel), 0.4 (owner, bench)
Lane B (protocol):       1.1 → 1.2 → 1.3 ──────────────→ 3.2 → 3.3 → 3.4 → 3.6
Lane C (sim):            1.4 → 1.5 → 4.1 (models) → 4.2 → 4.3 ─┘
Lane D (MCU):            (1.1) → 2.3 (pure, no pins needed) → [0.3] → 2.2 → 2.4 → 2.5 → 2.6 → 2.1*
Lane E (ESP refactor):   3.1 → 5.1 → 5.2 → 5.3
Lane F (community):      6.3 any time; 6.1/6.2 after first co-sim PNGs; 6.4 now; 6.5 last
```
*2.1 can start right after 1.4; it does not need real pins beyond flash.

Hardware-dependent work (2.2, 2.4 real pins, 2.1, 3.4, 3.6, any flashing) waits for Lane A. Everything else
proceeds with placeholder pins behind a `pins-placeholder` feature that CI forbids in release.

## 8. How the orchestrator runs this

- **Runtime**: one Fable 5.2 orchestrator session in an isolated container (no access to the
  owner's machine, no hardware), authenticated with the owner's Anthropic API key from an
  environment secret/file outside the repo. Workers: cheap models via the owner's local plugin
  (e.g. Terra) and OpenAI/Codex for cross-family review. Keys never land in the repo, logs or PRs.
- **Per WP**: orchestrator writes a short brief (goal, files, acceptance, budget cap), worker
  implements on `wp/<id>-<slug>`, CI must be green, reviewer(s) per tier, orchestrator merges
  into an integration branch; the owner merges to `main`.
- **Budget (owner's rule, 2026-11-11)**: Anthropic org credit is $320.19; spend target
  **$300**, hard ceiling **$310** (at least ~$10 must remain). **OpenAI is the execution engine**:
  implementation, tests, fixes and routine reviews run on OpenAI/Codex workers. Fable is frugal
  and spends on what needs top design skill: architecture decisions, splitting L packages, the
  link spec, safety reviews (S1–S9) and integration review. Fable writes briefs and reviews
  diffs; it does not type code. Suggested Anthropic split of the $300: Phase 0 analysis review
  ~$30, Phase 1 design/spec ~$60, Phase 2–3 safety and integration reviews ~$110, Phase 4 sim
  design ~$40, Phases 5–6 ~$30, reserve ~$30. Each WP gets a cap; at 80 % the worker stops and
  reports. At $300 cumulative the orchestrator stops new WPs and asks the owner. The hard ceiling
  is enforced on the provider side (workspace spend limit at $310), not by trusting the agent.
- **Quality bar**: clippy pedantic on core crates, no `unsafe` outside BSP/FFI (each block
  justified), every bug fix with a regression test, docs updated in the same PR, CHANGELOG entry.
- **Never**: flash hardware, touch option bytes/eFuses, commit factory images or keys, push to
  `main`, post outside GitHub without the owner.

## 9. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| Bootloader has no update window when the app is broken | A bad Rust build needs SWD to recover | WP-0.5 first; Renode tests that the app's update entry works before any release; D3 |
| v17 EEPROM migration rewrites calibration on downgrade | Changed fan behaviour after downgrade | WP-0.6 schema, preserve unknown bytes, EEPROM backup on the ESP32 |
| Xiaomi content leaking into the public repo | Legal/ethical | Private bundle only; CI uses clean-room stubs; review rule |
| Embassy clock init hangs in Renode | Blocks L1 | WP-1.4 spike; patch Renode model or adjust clock path in sim build |
| QEMU ⇄ Renode timing skew | Flaky co-sim | Timing asserted only in L1; L2 protocol-only with generous timeouts |
| Unknown display/touch parts | UI work blocked | UI behind traits; render via sim model first |
| ESP32 flash space | MCU image staging | Use inactive OTA slot under maintenance lease |
| Motor/interlock regressions | Physical damage | S1–S8, two-family review, Renode safety suite, HIL before release |
| Scope creep from "all stars" goals | Never ships | Phase gates; v1 = 3H only, robots in Phase 5 |

## 10. Decisions for the owner

| ID | Question | Recommendation |
|---|---|---|
| D1 | Keep the stock bootloader as the permanent loader (option A)? | **Decided 2026-11-11 by the owner: yes.** Rationale, narrowed to what STOCK_BOOTLOADER.md shows: in the emulated bootloader a power cut between two completed flash operations never bricked the device at any sampled point, as long as the image being installed is good; a cut during a sector erase or byte program is not modelled, and a primary that fails its CRC without a valid, different staging image ends in the erase loop. A downgrade to v17 stays possible while sectors 0–1 and the EEPROM layout are intact |
| D2 | Add an embassy-boot stage for on-MCU signatures and rollback (option B)? | Not for v1; revisit after WP-0.5 |
| D3 | If the bootloader has no recovery window, accept SWD as the recovery for a broken app? | **Decided 2026-11-12 by the owner: option (b) of STOCK_BOOTLOADER.md §8.** A minimal boot-attempt stage at the start of our image returns to the stock bootloader (restore VTOR and the SysTick interrupt, 20 s update window, no flash write) when previous boots did not reach a healthy mark; SWD is the fallback. The stage is implemented (WP-2.1c part 1, [BOOT_ATTEMPT.md](BOOT_ATTEMPT.md)) with emulator tests on the real bootloader; since the owner decision of 2026-11-13 a fault before the healthy mark stops the fan clock and requests a system reset (WP-2.1d), so three faulting starts are followed by the bootloader's window; a start that hangs without reaching a fault handler's reset is still not restarted, because no watchdog runs. The update entry is implemented (WP-2.1c part 2, [UPDATE_ENTRY.md](UPDATE_ENTRY.md)): on the stock `down update_fw` the application stops the fan, waits for standstill, does the stock flag protocol and resets; a requested hand-over clears the boot-attempt count |
| D4 | Repo docs in English? | Yes (matches the repo; widens the contributor pool) |
| D5 | Rename the repo to a platform name? | Later, after the second device works |
| D6 | Licence for the Rust MCU code | Keep Apache-2.0 (the repo licence) |
| D7 | How do users get a stock backup? | **Decided 2026-11-11 by the owner:** users never touch SWD; the ESP32 handles the STM32 side. SWD only during development. No modified Xiaomi binary is distributed. A separate future CLI (network/BT, factory-reset device) may come later |
| D9 | If Xiaomi's servers do not provide the stock MCU image, may the ESP32 install our MCU firmware without a stock backup? | **Decided 2026-11-11 by the owner: yes, only after explicit confirmation.** The confirmation text says there is no way back to stock and that Matter over MIIO (stock STM32 firmware kept) is the alternative. Documented in the README |
| D8 | Product/update policy: Xiaomi cloud and app keep control, firmware updates only via Matter | **Decided 2026-11-11 by the owner** |
