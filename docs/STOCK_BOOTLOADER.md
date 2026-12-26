# 3H stock bootloader, update and recovery

This reference covers the AC-M6-B01 bootloader captured with firmware v17.
For startup on all five boards see the [original firmware tests](../sim/stock-bootloader/README.md#original-firmware-startup).
Only the full 3H flash input contains the loader examined here.

**Reproduction.** The Rust [bootloader tests](../sim/stock-bootloader/README.md)
run both the unmodified loader from sectors 0–1 and a public stand-in on
CortexSim. Build the packed application and stand-ins as described there.
To include the original, set `AP3H_STOCK_FLASH` to an external 512 KiB
capture and run the following command from `mcu/`.

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test bootloader -- --include-ignored
```

Most cases supply synthetic slots, a flag byte and a scripted host. The
original-slot and v17 update-entry tests use the captured flash directly.

**Reading the evidence.** [T] names a Rust test or the helper containing
its assertions. Shared cases expand into separate tests for each loader.
[A] identifies a disassembly address. [I] marks an inference.

| Module | What to inspect |
| --- | --- |
| [machine](../sim/stock-bootloader/machine.rs) | Reset, execution stops, flash tracing and checks |
| [decision](../sim/stock-bootloader/decision.rs) | Flag, slot selection, recovery and handoff |
| [transfer](../sim/stock-bootloader/transfer.rs) | Polls, replies, receiver faults and update entry |
| [interruption](../sim/stock-bootloader/interruption.rs) | Flash cut points and subsequent boots |
| [compare](../sim/stock-bootloader/compare.rs) | Paired serial, reset and flash observations |
| [observation](../sim/stock-bootloader/observation.rs) | Peripheral monitors and scheduling checks |
| [application](../sim/stock-bootloader/application.rs) | Compiled application and loader integration |
| [models](../sim/stock-bootloader/models.rs) | Image, flash controller and reset assumptions |

The detailed timings and failure cases below come from simulation. See §9
for model limits and [the 3H hardware observations](PURIFIER_PROFILES.md#verification-by-model) for the scope of device testing.
In this document "boots X" means: the bootloader set VTOR and transferred control to the reset
vector of image X, and the primary slot holds X byte for byte. It says nothing about X working.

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
8. **Sectors 0–1 retained the loader.** The traced writes to sector 2 were
   confined to the flag byte, apart from sector erasure.
   [T `machine::Machine::run_for`, `machine::Machine::check`]

## 2. Flash map as the bootloader uses it

| Sector | Range | Use | Evidence |
|---|---|---|---|
| 0–1 | `0x08000000–0x08007FFF` | bootloader code and data | reset vector; never written [T `machine::Machine::check`] |
| 2 | `0x08008000–0x0800BFFF` | mode flag = the single byte at `0x08008000` | [A `0x080040B4`] |
| 3–5 | `0x0800C000–0x0803FFFF` | **primary** slot, `0x34000` bytes: header at `0x0800C000`, vector table at `0x0800C200` | [A `0x08003DEE`], erase set [T `decision::pair`] |
| 6–7 | `0x08040000–0x0807FFFF` | **staging** (secondary) slot, `0x40000` bytes: header at `0x08040000` | [A `0x08003F90`], erase set [T `transfer::install`] |

Slot header: word 0 = CRC, word 1 = total length in bytes counted from the slot base. The CRC
covers `[slot+8, slot+length)`: reflected polynomial `0xEDB88320`, initial value 0, no final XOR
[A `0x08003E10` table, `0x08003E58` update]. The independent [image builder](../sim/stock-bootloader/image.rs)
agrees with the packer [T `models::bitwise_crc_agrees_with_packer`] and
the bootloader accepts images it produces [T `decision::length`].

## 3. State diagram

```mermaid
stateDiagram-v2
    [*] --> Init: reset
    Init --> ReadFlag: clocks, GPIO, USART1, USART2, nominal 100 ms delay
    ReadFlag --> Verify: flag == 0x00
    ReadFlag --> Window: flag != 0x00

    state Verify {
        [*] --> Compare
        Compare --> Copy: CRC fields differ AND staging length in (0x1000, 0x74000] AND staging CRC valid and non-zero
        Compare --> CheckPrimary: otherwise
        Copy --> Good: erase sectors 3-5, copy byte by byte, primary length in range and CRC now matches
        Copy --> Bad: after the copy the primary length is outside [0x1000, 0x74000)
        Copy --> CheckPrimary: after the copy the CRC does not match
        CheckPrimary --> Good: primary CRC field == 0 (length not checked), or length in [0x1000, 0x74000) and CRC matches
        CheckPrimary --> Bad: CRC field non-zero AND (length out of range OR CRC mismatch)
    }
    Good --> App: VTOR = 0x0800C200, call [0x0800C204]
    Bad --> [*]: erase sectors 3-5, system reset (flag still 0)

    Window --> Window: send get_down, wait 100 ms for a reply, busy wait, up to 100 passes
    Window --> Receive: reply's second token starts with update_fw
    Window --> [*]: 100 passes done: erase sector 2, flag = 0x00, system reset

    Receive --> Blocks: erase sector 2 (flag reads 0xFF), erase sectors 6-7
    Blocks --> Blocks: good 128-byte block: write to staging, ACK. Bad block: NAK
    Blocks --> [*]: EOT: erase sector 2, flag = 0x00, ACK, system reset
    Blocks --> Window: CAN CAN, 32 failed waits for a block start, or the 25th repeat of a block: abort, pass counter continues
    Receive --> Receive: 32 failed waits in CRC mode: switch to checksum mode (NAK), 32 more before giving up
    Blocks --> Silent: 1024-byte block (STX), observed through 36 s, see section 6
    Silent --> [*]: power cycle (flag still 0xFF), model outcome
    App --> Window: the app's entry returns (flag untouched). Stalls at the first poll unless the app restored VTOR and the SysTick interrupt
    App --> [*]
```

Every transition is covered by a row in §4–§6.

## 4. Boot decision (flag == 0)

### 4.1 Flag semantics

| Flag byte | Behaviour | Evidence |
|---|---|---|
| `0x00` | Verify, then jump to the app. USART1 stays silent. | [T `decision::captured::zero_flag`] |
| `0x01`, `0x5A`, `0x80`, `0xFF` | Update window; when it ends, sector 2 is erased, the flag is programmed to `0x00`, system reset; the next boot takes the flag-zero path. | [T `decision::flag`] |

The code compares against zero only [A `0x080040C0`]. A separate loop for a `0xFF` state with a
10-pass limit exists [A `0x08003EF6–0x08003F50`] but the state byte is forced to 1 on entry
[A `0x08003E94`], and the measured window is 100 passes for flag `0xFF` too.

Who writes the flag:

| Writer | Value | When | Evidence |
|---|---|---|---|
| v17 app, routine `0x080199F6` | `0x01` (after erasing sector 2) | then waits 200 ms and requests a system reset according to disassembly. The test stops at the flag write. Its caller `0x08011518` handles the keyword `update_fw` in the reply to the application's own `get_down` poll; preconditions and timing: **open question Q1**. | [T `transfer::original_update_entry`], [A `0x08019A24–0x08019A2A`] |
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
  integrity check [A `0x08004074`], and without a length check: lengths 0, `0x0FFF`, `0x74000`
  and `0xFFFFFFFF` all boot [T `decision::unchecked`]. A staging image with CRC field zero is never copied
  [A `0x08003FC8`].
- **Length bounds.** Primary: `0x0FFF` rejected, `0x1000`, `0x1001`, `0x33FFF`, `0x34000`
  accepted [T `decision::length`]; the code's upper limit is `< 0x74000`
  [A `0x08004050`]. The same range is applied to the primary again right after a copy
  [A `0x08004018–0x08004022`], so a staging length of exactly `0x74000` would pass the staging
  check and fail this one (it cannot fit the slot in any case). Staging is copied only if its length is `> 0x1000`
  [T `decision::staging`] and `<= 0x74000` [A `0x08003FB0`].
- **The upper limit is larger than the slot.** A CRC-valid staging image of length `0x38000`
  is copied past the end of the primary slot into staging itself; in the model the result is the
  brick loop with both slots destroyed [T `decision::oversize`].
  The exact end state is model-dependent, because the copy programs cells that are not erased
  (§9); that the copy overwrites staging follows from the copy loop alone [A `0x08003FEA–0x08004006`].
  **Our packer must refuse any image longer than `0x34000` bytes including the `0x200` header.**
  v17 is `0x32204` bytes long, so the headroom over stock is `0x1DFC` bytes.

### 4.3 Hand-off to the application

The handoff test stops at the application entry [T `decision::handoff`].
It checks the USART divisors, enable bits and total debug byte count.
The GPIO and DMA clock details and individual line lengths below are
observations from the original trace.

| Item | Value | Consequence for our app |
|---|---|---|
| Entry | value at `0x0800C204`, reached by a call from `0x08003E04` (LR = `0x08003E07`) | returning enters the update loop (§5.1); never return by accident |
| VTOR | `0x0800C200` | — |
| Stack pointer | **not** loaded from `0x0800C200`; still the bootloader's stack (within `0x40` bytes below its initial value) | the app must set MSP itself before using the stack in earnest |
| PRIMASK | 0, thread mode | interrupts are globally enabled |
| NVIC | lines 15, 57, 58, 70 left enabled | disable and clear NVIC before installing handlers |
| SysTick | `CTRL = 0x5` measured: running, interrupt disabled (the bit is cleared at [A `0x080041A4`]) | reprogram it |
| Clocks | PLL from HSE selected, `PLLCFGR = 0x22400E08` (same as v17's app, PINMAP §clocks) | do not assume reset-state RCC |
| Peripherals left on | USART1 and USART2 enabled (`BRR 0x1E6` and `0xF3`), GPIOA/B/C, DMA2 clocks | reset them (RCC reset registers) first |
| Flash | locked | — |
| Watchdog | not started | the app owns IWDG entirely |
| Output | three status lines (24 + 22 + 23 bytes) on USART2, nothing on USART1 | — |

## 5. Update window (flag != 0)

| Fact | Value | Evidence |
|---|---|---|
| Link | USART1 (PA9/PA10, AF7), divisor `0x1E6` — the MIIO link of PINMAP, 115200 baud if HSE is 16 MHz [I, as in PINMAP] | [T `decision::handoff`] for the registers |
| Debug text | USART2, transmit only | [T `decision::handoff`] |
| Poll | the bootloader sends `get_down` + CR and waits up to 100 ms for a reply | [T `transfer::window`], [A `0x08004B14`] timeout argument |
| Passes | exactly 100, then flag = 0 and reset | [T `transfer::window`] |
| Silent peer | The captured loader produced 99 intervals of 141 ms in virtual time on CortexSim `dc4942a`. The test accepts 130–150 ms. The stand-in with instantaneous TX produced 205 ms per interval. | [T `transfer::original_window`, `transfer::public_window`] |
| Accepted reply | second space-separated token begins with `update_fw`; the first token and a trailing CR are not checked | [T `transfer::reply`], [A `0x0800421A–0x08004246`] |
| Ignored replies | `down none`, `ok`, `error`, `update_fw` alone, a near-miss keyword | [T `transfer::reply`] |
| On acceptance | sends a 14-byte `result` line (text at `0x080050B4`), then starts the receiver | [T `transfer::reply`] |

USART1 stayed silent on the flag-zero path [T `decision::captured::zero_flag`].
The monitor saw no GPIO input reads with pins held low or high on that path
or high during the update window [T `decision::pins`]. Reset-cause checks
and RAM markers remain open (Q5).

### 5.1 Entering the window by returning from the app

`0x08003DEC` calls the app entry [A `0x08003E04`]; if that call returns, main continues at
`0x080040EC` into the same delay and update loop as for a non-zero flag [A `0x080040EC–0x08004106`].

| App behaviour before returning | Result | Evidence |
|---|---|---|
| returns at once | one `get_down`, then silence: the reply wait depends on the HAL tick, and the SysTick interrupt was switched off at hand-off. No flash activity. | [T `transfer::captured::return_without_clock`] |
| writes VTOR = `0x08000000`, sets SysTick TICKINT, then returns | normal window: 100 polls then flag = 0 and reset; or, when the host offers an update, a complete transfer, reset, copy, boot of the new image. The app wrote no flash. | [T `transfer::captured::return_with_clock`] |

This is a test result for one stub, not a general guarantee. Conditions the stub met and a real
app must meet [I]: it returned with the bootloader's stack pointer and callee-saved registers
intact, had not touched the bootloader's RAM, left interrupts unmasked and SysTick counting, and
had not reconfigured clocks, USART1, GPIO or the SysTick reload. The stub is nine instructions
long [T `transfer::returns`]. The [boot-attempt tests](BOOT_ATTEMPT.md#tests) also exercise the compiled Rust application.

## 6. The XMODEM-like receiver (`0x080043AC`)

| Behaviour | Measured | Evidence |
|---|---|---|
| Start | erase sector 2 (flag now `0xFF`), erase sectors 6 and 7, then send `C` | [T `transfer::install`] |
| Modes | XMODEM-CRC (CRC-16, polynomial `0x1021`, big-endian) first; after 32 unanswered `C` it switches to NAK and 8-bit checksum | [T `transfer::checksum`], [A `0x080042C8`] |
| Block size | 128 bytes (SOH). Data is programmed to `0x08040000 + offset` as each block arrives, then ACK | [T `transfer::install`] |
| Sequence | 8-bit, wraps: 288 blocks received in order | [T `transfer::wrap`] |
| Bad check value, bad complement | NAK, block accepted on resend | [T `transfer::retry`] |
| Repeated block (previous number) | ACK, not written again | same |
| Out-of-sequence block (a later number) | More than 40 NAKs with no cancellation in 60 s of virtual time | [T `transfer::missing`] |
| Waiting for a block | 500 ms per byte wait [A `0x08004308`]. 32 failed waits for a block start (the counter at [A `0x08004420`] also counts unexpected bytes, not only timeouts): the first time, while still in CRC mode, this switches to checksum mode [A `0x080044D4–0x080044E2`]; otherwise → three CAN, back to polling. The pass counter is *not* restarted. | [T `transfer::stalled`] |
| Error budget | 25 [A `0x080043C6`], refilled by each new block. Repeats of the already-acknowledged block spend it: 24 repeats are acknowledged, the 25th is answered with a cancel. | [T `transfer::repeating`] |
| CAN CAN from the sender | ACK, back to polling | [T `transfer::cancelled`] |
| EOT | erase sector 2, flag = `0x00`, ACK, system reset | [T `transfer::install`] |
| Missing EOT | not needed for installation: a complete, CRC-valid staging image is installed at the next flag-zero boot anyway | [T `transfer::incomplete`] |
| Empty transfer (EOT at once) | staging is erased all the same; primary keeps running | [T `transfer::empty`] |
| **Second transfer in one session** | the staging write offset is not reset: the retry is written after the aborted bytes and cannot validate. A retry after the bootloader has reset works. | [T `transfer::second`] |
| **1024-byte block (STX)** | With the register model in §9, only the initial `C` appeared in the receiver log through 36 s of virtual time from reset. No staging byte was programmed. The flag stayed at `0xFF`. A cold boot with a silent host ran 100 polls and returned to the primary image. [T `transfer::captured::long_packet`] **Static evidence.** STX selects a `0x400`-byte receive [A `0x0800445E`], yet a good block is written with a fixed length of `0x80` [A `0x08004594`], and the packet buffer at `0x20002308` is followed `0x14C` bytes later by other RAM objects including the UART handles at `0x20002574` and `0x200025B4` [A `0x080043E2`, `0x08002E08`]. So even a "working" 1K transfer would store one eighth of the data, and the receive overwrites live RAM; what the real device does after that is unpredictable [I]. Never send STX. | as cited |
| Image size limit | none found in the receiver. More than `0x40000` bytes was **not tested**: Q4. | [A `0x08004288`] |

The receiver validates nothing about the image. Validation is the CRC check at the next boot (§4.2).

### 6.1 Comparing the stand-in and the captured loader

The [paired scenarios](../sim/stock-bootloader/compare.rs) compare the
USART1 byte stream, reset and flash operation history, and final flash from
the flag sector onward. Both loaders use instantaneous TX in these cases.
The comparison masks seven variable bytes in each `result` line and checks
the carriage return after byte 14. See also [end-to-end simulation](END_TO_END_SIMULATION.md).

- **Transfer start.** The loader erases sectors 2, 6 and 7 in order, then
  programs the flag byte with `0xFF`. [T `transfer::install`, `compare::normal`]
- **Silent waits.** The receiver repeats `C` or NAK only until the first
  block arrives. If the sender then stalls, the receiver waits silently
  before sending three CAN bytes. The interval from the last ACK to the
  first CAN at the TX register is 16,000 ms for the stand-in and within
  16,000–16,800 ms for the captured loader. These are virtual times.
  [T `transfer::stalled`, `compare::stall`, `compare::no_end`]

## 7. Power-cut behaviour

Each cut stops execution when the trace records the Nth erase command or
byte program. The test takes the resulting flash bytes into a fresh CPU,
RAM and peripheral state with a silent host. The model updates flash at
the operation boundary and accounts for busy time separately. The trace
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

What this does **not** cover: an image that is CRC-valid and does not work. The bootloader will
copy it and start it at every boot. From there only the app can reopen the window (§1 item 2).

## 8. Implications for the 3H application

- [Boot recovery](BOOT_ATTEMPT.md) handles a CRC-valid image that repeatedly
  starts but never reaches its healthy mark. On the fourth start, the
  application returns to the loader with its vector table and tick restored.
- [The packer](IMAGE_FORMAT.md) enforces size, nonzero CRC, stack address
  and reset-vector placement. A different valid staging image is installed
  on the next boot. Staging cannot serve as a permanent rollback copy.
  Restoring v17 requires a separate saved image.
- The ESP32 sender uses 128-byte XMODEM-CRC blocks. After an abort it
  waits for a new loader session. The loader erases staging on acceptance.
- [Update entry](UPDATE_ENTRY.md) uses sector 2 for the one-byte flag.
  Sectors 0 and 1 retain the manufacturer loader. The loader never starts
  or feeds IWDG in the observed paths. The application cannot rely on a
  watchdog continuing across the handoff.
- [Startup](HANDOFF.md) sets the stack pointer, masks and clears interrupt
  state, resets inherited peripherals and reprograms the clocks.

## 9. Model limits

The [test harness](../sim/stock-bootloader/README.md) runs one captured
revision and a public stand-in. Only the captured cases provide evidence
about the original loader. Other revisions or units may differ.

- **Time and interrupts.** CortexSim executes the instruction stream,
  including delay loops, with the STM32F412 clock model and a 16 MHz HSE.
  SysTick exceptions and peripheral delays use simulated time. The nominal
  100 ms delay argument [A `0x08004116`] does not determine the measured
  poll interval (§5). External interrupt traffic and real elapsed time
  remain unverified. [T `observation::update_window_peripherals`]
- **Repeatability.** The staged boot comparison varies RAM fill and host
  scheduling. The transfer test also varies the scheduler slice. Those
  comparisons cover the selected cases only.
  [T `decision::deterministic`, `observation::staged_boot_is_independent_of_host_slice_length`,
  `transfer::schedule`]
- **Flash.** The [bus monitor](../sim/stock-bootloader/observation/bus.rs)
  checks that the controller accepts each erase request. The [machine](../sim/stock-bootloader/machine.rs)
  compares requested and stored bytes at program watchpoints and records
  overlap in the oversized case. It checks loader contents, programmed
  byte counts and strict model errors.
  Recovery tests use the flash state described in §7. Programming already
  written cells in the oversized image case depends on flash model
  semantics. Option bytes, protection and analogue failure modes remain
  outside the evidence. [T `machine::Machine::check`,
  `models::flash_needs_unlock_and_only_erasure_restores_ones`]
- **Serial link.** The [scripted peer](../sim/stock-bootloader/host.rs)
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
  establish selection only. The [application tests](../sim/stock-bootloader/application.rs)
  separately exercise the compiled firmware.

## 10. Limits of the evidence

| ID | What remains uncertain |
| --- | --- |
| Q1 | The v17 command table routes `update_fw` to the update routine through a poll reply. The routine sends no reply itself. Exact timing, trailing characters and any fan or door preconditions are unconfirmed. The [stand-in application](../sim/standin/README.md) makes simplifying assumptions. |
| Q2 | Poll intervals and receiver waits use virtual time. Hardware timing remains unverified. |
| Q3 | The flash capture does not establish option-byte settings, write protection, the hardware watchdog option or brownout behavior. |
| Q4 | The model ends at `0x0807FFFF`. It cannot characterize access beyond the end of flash. |
| Q5 | No sampled boot path uses a GPIO to enter the window. Untested startup paths and reset causes remain possible. |
| Q6 | Flash operations are atomic in the harness. Power loss during a single erase or program is unmodeled. |
| Q7 | Delayed replies split over successive polls are outside the UART timing model. |
| Q8 | CortexSim runs both loaders. The [stand-in](../sim/standin/README.md) reproduces selected behaviour. It cannot establish how the original responds outside those cases. |
| Q9 | Reset tests assume peripheral reset values. Other inherited peripheral states remain unverified. |
