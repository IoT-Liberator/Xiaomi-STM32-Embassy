# Purifier bootloaders and recovery

The [product](../../mcu/products/purifier/catalogue.rs) selects a
[loader contract](../../mcu/loaders/purifier.rs). Its application
region, entry point and update mechanism determine which bytes the receiver
expects. The [memory resolver](../../mcu/products/purifier/memory.rs) checks
the regions against the processor's banks before the firmware is linked.

| Purifier | Entry and receiver | Evidence boundary |
| --- | --- | --- |
| Mi Air Purifier 3H (`mb3`) | [Call into a native slot](handoff.md). A flag requests reception by the original loader. | The complete flash image from AC-M6-B01 running v17 includes the loader examined below. |
| Xiaomi Smart Air Purifier Elite (`meb1`) | Reset entry. The [application receives and stages the file](update-entry.md#elite). | The receiver can be simulated. The subsequent loader copy is unobserved. |
| Xiaomi Smart Air Purifier 4 and 4 Pro (`mb5`, `vb4`), Smartmi (`za1`) | Reset entry. The application [marks a page](update-entry.md#4-4-pro-and-smartmi) for the loader. | Mark locations differ. A completed transfer on one 4 Pro establishes no result for the other boards. |
| Mi Air Purifier 3C (`mb4`, `mb4a`), Xiaomi Smart Air Purifier 4 Lite (`rmb1`) | Observed application only. SRAM remaps the vectors. | Simulation only. The applications reject update requests. The transfer length does not establish a flash partition or a recovery route. |

The [original firmware tests](../../sim/stock-bootloader/README.md#original-firmware-startup)
exercise all eight profiles. Only the full 3H flash input includes an original
loader. The application scenarios for the other products start at their vectors.

## Reproduce the 3H observations

The Rust [bootloader tests](../../sim/stock-bootloader/README.md)
run both the unmodified loader from sectors 0–1 and a public stand-in on
CortexSim. Build the packed application and stand-ins as described there.
For the [private cases](../../sim/stock-bootloader/README.md#private-capture),
set `AP3H_STOCK_FLASH` to a lawfully obtained 512 KiB capture kept outside
the repository. Run the following command from `mcu/` on a trusted host.

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test bootloader -- --include-ignored
```

Most cases supply synthetic slots, a flag byte and a scripted host. The
original-slot and v17 update-entry tests use the captured flash directly.

**Reading the evidence.** [T] names a Rust test or the helper containing
its assertions. Shared cases expand into separate tests for each loader.
[C] marks a confirmed fact without a test of its own. [I] marks an inference.

| Module | What to inspect |
| --- | --- |
| [machine](../../sim/stock-bootloader/machine.rs) | Reset, execution stops, flash monitoring and checks |
| [decision](../../sim/stock-bootloader/decision.rs) | Flag, slot selection, recovery and handoff |
| [transfer](../../sim/stock-bootloader/transfer.rs) | Polls, replies, receiver faults and update entry |
| [interruption](../../sim/stock-bootloader/interruption.rs) | Flash cut points and subsequent boots |
| [compare](../../sim/stock-bootloader/compare.rs) | Paired serial, reset and flash observations |
| [observation](../../sim/stock-bootloader/observation.rs) | Peripheral monitors and scheduling checks |
| [application](../../sim/stock-bootloader/application.rs) | Compiled application and loader integration |
| [models](../../sim/stock-bootloader/models.rs) | Image, flash controller and reset assumptions |

The detailed timings and failure cases below come from simulation. See §9
for model limits and [the 3H hardware observations](../apps/purifier/README.md#verification-by-model) for the scope of device testing.
In this document “boots X” means that the bootloader set VTOR and transferred
control to the reset vector of image X, and the primary slot holds X byte for
byte. Separate tests check what the firmware does after reset.

## 1. Observed behavior

1. **Before the app is entered, the mode flag at `0x08008000` alone selects update mode.** Zero
   selects verification. Any other value opens the update window. Neither sampled path read GPIO inputs.
   [T `decision::flag`,
   `decision::captured::zero_flag`, `decision::pins`]
2. **With the flag at zero the bootloader opens no window on its own, whatever the state of the
   app**, and never talks to the ESP32 before the hand-off.
   [T `transfer::no_flag`]
   **The hand-off is a call, and an app that returns from its entry lands in the update loop.**
   As entered, that loop stalls at its first poll (the hand-off switched the SysTick interrupt
   off, so the reply timeout never expires). If the app first sets VTOR back to `0x08000000` and
   re-enables the SysTick interrupt, the full window runs and an image can be installed, without
   the app writing flash. [T `transfer::captured::return_without_clock`,
   `transfer::captured::return_with_clock`]
   SWD is the known recovery route if the app can do neither (§10, Q5).
3. **A primary image that fails its CRC is erased.** Without usable staging,
   the loader repeatedly erases sectors 3–5 and resets. An intact staging
   image with the same CRC field can restore the primary on the second boot.
   [T `decision::pair`, `decision::wear`, `decision::heal`]
4. **A valid staging image whose CRC field differs from the primary's is always installed** at
   the next flag-zero boot, even over a healthy primary. Staging is a pending update, not a
   fallback slot. [T `decision::pair` case `valid_replaced`]
5. **Every sampled interruption recovered a bootable image in the model.**
   The tests restart from the bytes committed at a flash operation boundary.
   Power loss within a physical erase or program remains open (§7, §9, Q6).
   [T `interruption::transfer`, `interruption::copy`, `interruption::erase`]
6. **Send 128-byte XMODEM blocks.** A 1024-byte block left the receiver
   silent through the simulated deadline under the register assumptions in §9.
   A second transfer in one session landed at the wrong offset. The oversized
   image in §4.2 damaged both slots.
   [T `transfer::long_block`, `transfer::second`, `decision::oversize`]
7. **No watchdog start or feed was observed.** [T `observation::watchdog`]
8. **Sectors 0–1 retained the loader.** The observed writes to sector 2 were
   confined to the flag byte, apart from sector erasure.
   [T `machine::Machine::run_for`, `machine::Machine::check`]

## 2. Flash map as the bootloader uses it

| Sector | Range | Use | Evidence |
|---|---|---|---|
| 0–1 | `0x08000000–0x08007FFF` | bootloader code and data | reset vector; never written [T `machine::Machine::check`] |
| 2 | `0x08008000–0x0800BFFF` | mode flag = the single byte at `0x08008000` | [C] |
| 3–5 | `0x0800C000–0x0803FFFF` | **primary** slot, `0x34000` bytes: header at `0x0800C000`, vector table at `0x0800C200` | [C], erase set [T `decision::pair`] |
| 6–7 | `0x08040000–0x0807FFFF` | **staging** (secondary) slot, `0x40000` bytes: header at `0x08040000` | [C], erase set [T `transfer::install`] |

The first word of the native header contains the CRC. The second holds the
total length in bytes counted from the slot base. The CRC covers
`[slot+8, slot+length)` using reflected polynomial `0xEDB88320`, initial
value 0 and no final XOR [C]. The independent
[image builder](../../sim/stock-bootloader/image.rs) agrees with the packer
[T `models::bitwise_crc_agrees_with_packer`] and the bootloader accepts
images it produces [T `decision::length`].

### Distribution boundary

The upper bound of 208 KiB applies to the **native 3H image**, including the
512-byte slot header. In a [version 2 distribution package](image-formats.md)
the sender verifies and removes a separate 512-byte signing envelope. It
transmits the complete native image unchanged. Bytes 8 through 511 in the
new native image remain `ff`. The loader receives the same bytes as the simulator
using `target/pack/mb3.bin`. The second header in the package becomes the
first and only header in the slot.

For signed 3H version 1 packages such as 0.9.4, the authenticated file
itself is the native image. Its metadata is covered by the slot CRC.
Removing or rewriting those bytes would invalidate that image. See
[package authentication and extraction](../../mcu/xtask/src/package.rs)
for the version-specific rule.

## 3. State diagram

```mermaid
flowchart TD
    Start["Reset and initialise"] --> Flag{"Mode flag"}
    Flag -->|Zero| Verify{"Different, valid<br/>staging image?"}
    Flag -->|Nonzero| Window["Poll the host<br/>Up to 100 passes"]
    Verify -->|Yes| Copy["Erase primary<br/>Copy staging"]
    Verify -->|No| Check{"Primary accepted?"}
    Copy --> Check
    Check -->|Yes| Call["Select early vectors<br/>Call application"]
    Check -->|No| Erase["Erase primary<br/>Reset with flag zero"]
    Call -->|Return with tick restored| Window
    Window -->|Offer| Receive["Erase flag and staging<br/>Receive 128-byte blocks"]
    Window -->|Timeout| Reset["Clear flag and reset"]
    Receive -->|End of transfer| Reset
    Receive -->|Abort| Window

    classDef slot fill:#ddf4ef,stroke:#167468,color:#142d2a
    classDef radio fill:#e7f1ff,stroke:#356ba6,color:#112f50
    classDef warning fill:#ffebe9,stroke:#b5443d,color:#572520
    class Copy,Call slot
    class Window,Receive radio
    class Erase warning
```

This diagram follows the normal boot decision and update path. The
decision matrix in §4.2 gives
the exact length and CRC conditions. The [update window](#5-update-window-flag--0)
needs a running tick when the application returns. The
[receiver tests](#6-the-xmodem-like-receiver) cover failed blocks, retries,
cancellation and the observed silence after a 1024-byte block.

## 4. Boot decision (flag == 0)

### 4.1 Flag semantics

| Flag byte | Behaviour | Evidence |
|---|---|---|
| `0x00` | Verify, then jump to the app. USART1 stays silent. | [T `decision::captured::zero_flag`] |
| `0x01`, `0x5A`, `0x80`, `0xFF` | Update window; when it ends, sector 2 is erased, the flag is programmed to `0x00`, system reset; the next boot takes the flag-zero path. | [T `decision::flag`] |

Only zero is special [C]. A shorter window of 10 passes for a `0xFF` flag exists but is never
used [C]. The measured window is 100 passes for flag `0xFF` too.

Who writes the flag:

| Writer | Value | When | Evidence |
|---|---|---|---|
| v17 app | `0x01` (after erasing sector 2) | then waits 200 ms and requests a system reset [C]. The test stops at the flag write. The app does this on the keyword `update_fw` in the reply to the application's own `get_down` poll; preconditions and timing: **open question Q1**. | [T `transfer::original_update_entry`] |
| bootloader, start of a transfer | sector 2 erased, so `0xFF` | before staging is erased | [T `transfer::install`] |
| bootloader, EOT | `0x00` | before the reset | same |
| bootloader, window expiry | `0x00` | before the reset | [T `decision::flag`] |

### 4.2 Primary × staging matrix (flag = 0, measured)

`P` and `S` are two different CRC-valid synthetic images. "Brick" = endless reset loop.

| Primary ↓ / Staging → | same as primary | valid, different | corrupt | erased | CRC field 0 |
|---|---|---|---|---|---|
| valid | boot P | **copy S, boot S** | boot P | boot P | boot P |
| payload corrupt (CRC mismatch) | brick | copy S, boot S | brick | brick | brick |
| erased | brick | copy S, boot S | brick | brick | brick |
| CRC field 0, payload corrupt | **boot P unchecked** | copy S, boot S | boot P | boot P | boot P |

[T `decision::pair` — all 20 cells, including the sectors erased on each boot]

The untouched capture itself (both stock slots, flag 0) goes straight to the stock app's reset
vector with no flash operation [T `decision::original_slots`]. With the flag set, an
update also replaces an *erased* primary [T `transfer::install`].

Details that matter:

- **Brick loop.** Each pass erases sectors 3, 4, 5 and requests a reset; twelve consecutive
  passes were identical. The flag sector is not touched, so the flag stays 0 and the window never
  opens. That it never ends is an inference [I]: every pass starts from reset with identical
  flash, and the result does not depend on RAM contents
  [T `decision::deterministic`]. [T `decision::wear`] On hardware this loop
  would consume erase cycles for as long as the device is powered [I: each pass issues three
  sector-erase commands; whether the part skips already-erased sectors is not modelled].
- **Self-heal when staging holds the same image.** Primary corrupt, staging intact with the same
  CRC field: first boot erases the primary and resets (equal fields suppress the copy); second
  boot sees different fields, copies, boots. [T `decision::heal`]
  This is how a stock unit, whose two slots carry the same header, survives primary corruption.
  The table's "corrupt / same" cell is the case where staging is corrupt in the same way.
- **CRC field 0 is a bypass.** A primary whose CRC field is zero is started (when no eligible
  staging image is copied over it first) without any
  integrity check [C], and without a length check: lengths 0, `0x0FFF`, `0x74000`
  and `0xFFFFFFFF` all boot [T `decision::unchecked`]. A staging image with CRC field zero
  is never copied [C].
- **Length bounds.** Primary: `0x0FFF` rejected, `0x1000`, `0x1001`, `0x33FFF`, `0x34000`
  accepted [T `decision::length`]; the loader's upper limit
  is `< 0x74000` [C]. The same range is applied to the primary again right after a
  copy [C], so a staging length of exactly `0x74000` would pass the staging
  check and fail this one (it cannot fit the slot in any case). Staging is copied only if its length is `> 0x1000`
  [T `decision::staging`] and `<= 0x74000` [C].
- **The upper limit is larger than the slot.** A CRC-valid staging image of length `0x38000`
  is copied past the end of the primary slot into staging itself; in the model the result is the
  brick loop with both slots destroyed [T `decision::oversize`].
  The exact end state is model-dependent, because the copy programs cells that are not erased
  (§9); that the copy overwrites staging is certain [C].
  **Our packer must refuse any image longer than `0x34000` bytes including the `0x200` header.**
  v17 is `0x32204` bytes long, so the headroom over stock is `0x1DFC` bytes.

### 4.3 Hand-off to the application

The handoff test stops at the application entry [T `decision::handoff`].
It checks the USART divisors, enable bits and total debug byte count.
The GPIO and DMA clock details and individual line lengths below are
observations of the original loader in the simulator.

| Item | Value | Consequence for our app |
|---|---|---|
| Entry | value at `0x0800C204`, reached by a call, so LR points into the loader | returning enters the update loop (§5.1); never return by accident |
| VTOR | `0x0800C200` | — |
| Stack pointer | **not** loaded from `0x0800C200`; still the bootloader's stack (within `0x40` bytes below its initial value) | the app must set MSP itself before using the stack in earnest |
| PRIMASK | 0, thread mode | interrupts are globally enabled |
| NVIC | lines 15, 57, 58, 70 left enabled | disable and clear NVIC before installing handlers |
| SysTick | `CTRL = 0x5` measured: running, interrupt disabled (the loader clears the bit [C]) | reprogram it |
| Clocks | PLL from HSE selected, `PLLCFGR = 0x22400E08`, also used by the [v17 application](../boards/purifier/ac-m6-b01.md#2-clock-tree-and-system) | do not assume reset-state RCC |
| Peripherals left on | USART1 and USART2 enabled (`BRR 0x1E6` and `0xF3`), GPIOA/B/C, DMA2 clocks | reset them (RCC reset registers) first |
| Flash | locked | — |
| Watchdog | not started | the app owns IWDG entirely |
| Output | three status lines (24 + 22 + 23 bytes) on USART2, nothing on USART1 | — |

## 5. Update window (flag != 0)

| Fact | Value | Evidence |
|---|---|---|
| Link | [MIIO USART1](../boards/purifier/ac-m6-b01.md#42-uarts), PA9/PA10 AF7, divisor `0x1E6`. An inferred 16 MHz HSE and the loader’s PLL setup give a 56 MHz APB2 clock, so the divisor yields nominal 115200 baud [I]. | [T `decision::handoff`] for the registers |
| Debug text | USART2, transmit only | [T `decision::handoff`] |
| Poll | the bootloader sends `get_down` + CR and waits up to 100 ms for a reply | [T `transfer::window`], timeout [C] |
| Passes | exactly 100, then flag = 0 and reset | [T `transfer::window`] |
| Silent peer | The captured loader produced 99 intervals of 141 ms in virtual time on CortexSim `dc4942a`. The test accepts 130–150 ms. The stand-in with instantaneous TX produced 205 ms per interval. | [T `transfer::original_window`, `transfer::public_window`] |
| Accepted reply | second space-separated token begins with `update_fw`; the first token and a trailing CR are not checked | [T `transfer::reply`], [C] |
| Ignored replies | `down none`, `ok`, `error`, `update_fw` alone, a near-miss keyword | [T `transfer::reply`] |
| On acceptance | sends a 14-byte `result` line, then starts the receiver | [T `transfer::reply`] |

USART1 stayed silent on the flag-zero path [T `decision::captured::zero_flag`].
The monitor saw no GPIO input reads with pins held low or high on that path
or high during the update window [T `decision::pins`]. Reset-cause checks
and RAM markers remain open (Q5).

### 5.1 Entering the window by returning from the app

The loader calls the app entry. If that call returns, the loader continues with the same delay
and update loop as for a non-zero flag [C].

| App behaviour before returning | Result | Evidence |
|---|---|---|
| returns at once | one `get_down`, then silence: the reply wait depends on the HAL tick, and the SysTick interrupt was switched off at hand-off. No flash activity. | [T `transfer::captured::return_without_clock`] |
| writes VTOR = `0x08000000`, sets SysTick TICKINT, then returns | normal window: 100 polls then flag = 0 and reset; or, when the host offers an update, a complete transfer, reset, copy, boot of the new image. The app wrote no flash. | [T `transfer::captured::return_with_clock`] |

This is a test result for one stub, not a general guarantee. Conditions the stub met and a real
app must meet [I]: it returned with the bootloader's stack pointer and callee-saved registers
intact, had not touched the bootloader's RAM, left interrupts unmasked and SysTick counting, and
had not reconfigured clocks, USART1, GPIO or the SysTick reload. The stub is nine instructions
long [T `transfer::returns`]. The [boot-attempt tests](boot-attempt.md#tests) also exercise the compiled Rust application.

## 6. The XMODEM-like receiver

| Behaviour | Measured | Evidence |
|---|---|---|
| Start | erase sector 2 (flag now `0xFF`), erase sectors 6 and 7, then send `C` | [T `transfer::install`] |
| Modes | XMODEM-CRC (CRC-16, polynomial `0x1021`, big-endian) first; after 32 unanswered `C` it switches to NAK and 8-bit checksum | [T `transfer::checksum`], [C] |
| Block size | 128 bytes (SOH). Data is programmed to `0x08040000 + offset` as each block arrives, then ACK | [T `transfer::install`] |
| Sequence | 8-bit, wraps: 288 blocks received in order | [T `transfer::wrap`] |
| Bad check value, bad complement | NAK, block accepted on resend | [T `transfer::retry`] |
| Repeated block (previous number) | ACK, not written again | same |
| Out-of-sequence block (a later number) | More than 40 NAKs with no cancellation in 60 s of virtual time | [T `transfer::missing`] |
| Waiting for a block | 500 ms per byte wait [C]. 32 failed waits for a block start (unexpected bytes count too, not only timeouts [C]): the first time, while still in CRC mode, this switches to checksum mode [C]; otherwise → three CAN, back to polling. The pass counter is *not* restarted. | [T `transfer::stalled`] |
| Error budget | 25 [C], refilled by each new block. Repeats of the already-acknowledged block spend it: 24 repeats are acknowledged, the 25th is answered with a cancel. | [T `transfer::repeating`] |
| CAN CAN from the sender | ACK, back to polling | [T `transfer::cancelled`] |
| EOT | erase sector 2, flag = `0x00`, ACK, system reset | [T `transfer::install`] |
| Missing EOT | not needed for installation: a complete, CRC-valid staging image is installed at the next flag-zero boot anyway | [T `transfer::incomplete`] |
| Empty transfer (EOT at once) | staging is erased all the same; primary keeps running | [T `transfer::empty`] |
| **Second transfer in one session** | the staging write offset is not reset: the retry is written after the aborted bytes and cannot validate. A retry after the bootloader has reset works. | [T `transfer::second`] |
| **1024-byte block (STX)** | With the register model in §9, only the initial `C` appeared in the receiver log through 36 s of virtual time from reset. No staging byte was programmed. The flag stayed at `0xFF`. A cold boot with a silent host ran 100 polls and returned to the primary image. [T `transfer::captured::long_packet`] **Why.** STX selects a `0x400`-byte receive, yet a good block is written with a fixed length of `0x80`, and the packet buffer holds only `0x14C` bytes. Other data of the loader follows it, including its UART state [C]. So even a "working" 1K transfer would store one eighth of the data, and the receive overwrites live RAM; what the real device does after that is unpredictable [I]. Never send STX. | as cited |
| Image size limit | none found in the receiver. More than `0x40000` bytes was **not tested**: Q4. | [C] |

The receiver validates nothing about the image. Validation is the CRC check at the next boot (§4.2).

### 6.1 Comparing the stand-in and the captured loader

The [paired scenarios](../../sim/stock-bootloader/compare.rs) compare the
USART1 byte stream, reset and flash operation history, and final flash from
the flag sector onward. Both loaders use instantaneous TX in these cases.
The comparison masks seven variable bytes in each `result` line and checks
the carriage return after byte 14. See also [end-to-end simulation](../simulation/paired-controllers.md).

- **Transfer start.** The loader erases sectors 2, 6 and 7 in order, then
  programs the flag byte with `0xFF`. [T `transfer::install`, `compare::normal`]
- **Silent waits.** The receiver repeats `C` or NAK only until the first
  block arrives. If the sender then stalls, the receiver waits silently
  before sending three CAN bytes. The interval from the last ACK to the
  first CAN at the TX register is 16,000 ms for the stand-in and within
  16,000–16,800 ms for the captured loader. These are virtual times.
  [T `transfer::stalled`, `compare::stall`, `compare::no_end`]

## 7. Power-cut behaviour

Each cut stops execution when the monitor records the Nth erase command or
byte program. The test takes the resulting flash bytes into a fresh CPU,
RAM and peripheral state with a silent host. The model updates flash at
the operation boundary and accounts for busy time separately. The monitor
cannot establish when a physical cell finishes changing. Sampling uses
one pair of synthetic images and excludes torn operations (Q6).

| Phase | Cut points swept | Result | Evidence |
|---|---|---|---|
| Transfer into staging (primary = P, sending S) | first 5 and last 4 operations, plus 6 evenly spread, out of `len(S)+6` | always boots. P unless every data byte was already staged, then S. After any cut before the final flag write the flag is non-zero, so the window reopens first (100 polls). | [T `interruption::transfer`] |
| Copy staging → primary | same sampling, out of `len(S)+3` | always ends in S within two boots | [T `interruption::copy`] |
| Erase of a CRC-bad primary, staging holds the same image intact | after each of the 3 erases | heals to P | [T `interruption::erase`] |

Why the copy is restartable: staging is not modified by the copy
[T `decision::pair`, staging marker assertion], and a partly written primary
either has a different CRC field (copy again) or the same field and a bad CRC (erase, reset, copy).

A CRC-valid image can still fail after startup. Once primary and staging
have the same CRC, the loader skips the copy on subsequent flag-zero
boots and calls the primary again. Only the application can reopen the
window from there (§1 item 2).

## 8. Implications for the 3H application

- [Boot recovery](boot-attempt.md) handles a CRC-valid image that repeatedly
  starts but never reaches its healthy mark. On the fourth start, the
  application returns to the loader with its vector table and tick restored.
  The application qualifies a successful start from sustained motor
  supervision, even with no radio replies.
- [The packer](image-formats.md) enforces size, nonzero CRC, stack address
  and reset-vector placement. A different valid staging image is installed
  on the next boot. Staging cannot serve as a permanent rollback copy.
  Restoring v17 requires a separate saved image.
- The ESP32 sender uses 128-byte XMODEM-CRC blocks. After an abort it
  waits for a new loader session. The loader erases staging on acceptance.
- [Update entry](update-entry.md) uses sector 2 for the one-byte flag.
  Sectors 0 and 1 retain the manufacturer loader. The loader never starts
  or feeds IWDG in the observed paths. The application cannot rely on a
  watchdog continuing across the handoff.
- [Startup](handoff.md) sets the stack pointer, masks and clears interrupt
  state, resets inherited peripherals and reprograms the clocks.

## 9. Model limits

The [test harness](../../sim/stock-bootloader/README.md) runs one original
revision and a public stand-in. Only the cases with the original loader
describe it. Other revisions or units may differ.

- **Time and interrupts.** CortexSim executes the instruction stream,
  including delay loops, with the STM32F412 clock model and a 16 MHz HSE.
  SysTick exceptions and peripheral delays use simulated time. The nominal
  100 ms delay [C] does not determine the measured
  poll interval (§5). External interrupt traffic and real elapsed time
  remain unverified. [T `observation::update_window_peripherals`]
- **Repeatability.** The staged boot comparison varies RAM fill and host
  scheduling. The transfer test also varies the scheduler slice. Those
  comparisons cover the selected cases only.
  [T `decision::deterministic`, `observation::staged_boot_is_independent_of_host_slice_length`,
  `transfer::schedule`]
- **Flash.** The [bus monitor](../../sim/stock-bootloader/observation/bus.rs)
  checks that the controller accepts each erase request. The [machine](../../sim/stock-bootloader/machine.rs)
  compares requested and stored bytes at program watchpoints and records
  overlap in the oversized case. It checks loader contents, programmed
  byte counts and strict model errors.
  Recovery tests use the flash state described in §7. Programming already
  written cells in the oversized image case depends on flash model
  semantics. Option bytes, protection and analogue failure modes remain
  outside the evidence. [T `machine::Machine::check`,
  `models::flash_needs_unlock_and_only_erasure_restores_ones`]
- **Serial link.** The [scripted peer](../../sim/stock-bootloader/host.rs)
  queues USART1 replies in a FIFO. This arrangement cannot establish
  framing, overrun or noise behaviour on a physical link. The stand-in
  window measurement (§5) and paired comparisons (§6.1) use instantaneous
  TX to isolate register writes.
- **STX exception.** Only the captured loader's 1024-byte case uses an
  additional model for three reserved USART1 offsets. Reads at `+0x20`
  return zero. Offsets `+0x2C` and `+0x34` start at zero and return the
  last written value. The monitor checks access counts separately for
  each offset. Strict checks remain enabled. The stand-in runs without
  this model. The observed silence cannot predict a physical response.
  [T `observation::observe_reserved_uart`, `transfer::long_block`]
- **Entering the slot.** A synthetic slot match and reset-vector handoff
  establish selection only. The [application tests](../../sim/stock-bootloader/application.rs)
  separately exercise the compiled firmware.

## 10. Limits of the evidence

| ID | What remains uncertain |
| --- | --- |
| Q1 | v17 takes `update_fw` as a reply to its poll and enters the update. It sends no reply itself. Exact timing, trailing characters and any fan or door preconditions are unconfirmed. The [stand-in application](../../sim/standin/README.md) makes simplifying assumptions. |
| Q2 | Poll intervals and receiver waits use virtual time. Hardware timing remains unverified. |
| Q3 | The flash contents do not establish option-byte settings, write protection, the hardware watchdog option or brownout behavior. |
| Q4 | The model ends at `0x0807FFFF`. It cannot characterize access beyond the end of flash. |
| Q5 | No sampled boot path uses a GPIO to enter the window. Untested startup paths and reset causes remain possible. |
| Q6 | Flash operations are atomic in the harness. Power loss during a single erase or program is unmodeled. |
| Q7 | Delayed replies split over successive polls are outside the UART timing model. |
| Q8 | CortexSim runs both loaders. The [stand-in](../../sim/standin/README.md) reproduces selected behaviour. It cannot establish how the original responds outside those cases. |
| Q9 | Reset tests assume peripheral reset values. Other inherited peripheral states remain unverified. |
