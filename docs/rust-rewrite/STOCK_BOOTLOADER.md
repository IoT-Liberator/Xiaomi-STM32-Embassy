# Stock bootloader: entry, update and recovery (WP-0.5)

Status: measured 2026-11-12 on the owner's v17 flash capture. Safety package (S6, S9).

**Method.** The unmodified bootloader (flash sectors 0–1, `0x08000000–0x08007FFF`) runs in our
Unicorn harness, [`sim/stock-bootloader`](../../sim/stock-bootloader/README.md). Slots and the mode
flag are synthetic, so each scenario is exact and repeatable. Evidence tags:

- **[T name]** — an emulator test. `BD::` is `tests/test_boot_decision.py`, `UM::` is
  `tests/test_update_mode.py`. The test fails if the claim stops being true.
- **[A addr]** — read from the disassembly at that address; not executed, or executed only as part
  of a tagged test.
- **[I]** — inference. Not proven; the reasoning is given.

Nothing here was observed on hardware. Model limits are in §9 and bound every [T] claim.
In this document "boots X" means: the bootloader set VTOR and transferred control to the reset
vector of image X, and the primary slot holds X byte for byte. It says nothing about X working.

## 1. Summary for decisions

1. **Before the app is entered, the mode flag at `0x08008000` alone selects update mode.** Zero
   boots the app; any other value opens the update window. No GPIO input is read on either path.
   [T BD::test_any_nonzero_flag_enters_update_mode_then_clears_it,
   BD::test_zero_flag_boots_without_polling_the_host, BD::test_no_gpio_input_level_changes_the_flag_zero_path]
2. **With the flag at zero the bootloader opens no window on its own, whatever the state of the
   app**, and never talks to the ESP32 before the hand-off.
   [T UM::test_no_update_without_the_flag_even_if_the_host_offers_one] This triggers decision
   **D3** in SITE_PLAN, with one qualification:
   **the hand-off is a call, and an app that returns from its entry lands in the update loop.**
   As entered, that loop stalls at its first poll (the hand-off switched the SysTick interrupt
   off, so the reply timeout never expires). If the app first sets VTOR back to `0x08000000` and
   re-enables the SysTick interrupt, the full window runs and an image can be installed, without
   the app writing flash. [T UM::test_app_that_returns_reaches_the_update_loop_but_stalls_at_the_first_poll,
   UM::test_app_that_restores_vtor_and_tick_then_returns_gets_a_working_window_with_flag_zero]
   An app that neither sets the flag nor returns this way can only be replaced over SWD.
3. **A primary image that fails its CRC is erased.** Without a valid, *different* staging image
   the bootloader then resets for ever and erases sectors 3–5 on every pass: no window, and
   flash wear. [T BD::test_primary_secondary_matrix, BD::test_reset_loop_wears_three_sectors_per_pass_and_never_ends]
4. **A valid staging image whose CRC field differs from the primary's is always installed** at
   the next flag-zero boot, even over a healthy primary. Staging is a pending update, not a
   fallback slot. [T BD::test_primary_secondary_matrix `valid`/`valid-other`]
5. **A power cut between two completed flash operations never bricked the device** at any
   sampled point of a transfer, a copy, or a bad-primary erase, as long as the image being
   installed is itself good. [T UM::test_power_cut_*] **S6 is not fully demonstrated:** a cut
   *during* a sector erase or a byte program is not modelled (§7, §9, Q6).
6. **The receiver takes 128-byte XMODEM blocks only.** In the model a 1024-byte block silences
   it until a power cycle. A second transfer in one session is written at the wrong offset. An image longer
   than `0x34000` destroys both slots. [T UM::test_1k_blocks_silence_the_receiver,
   UM::test_second_transfer_in_the_same_session_lands_at_the_wrong_offset,
   BD::test_oversize_staging_image_destroys_both_slots]
7. **The bootloader never starts or feeds a watchdog.** [T BD::test_bootloader_never_touches_the_watchdog]
8. **It never erased or programmed its own sectors 0–1** in any scenario; in sector 2 it erases
   the sector and programs only the flag byte. [T `assert_s9`, applied to every scenario run]

## 2. Flash map as the bootloader uses it

| Sector | Range | Use | Evidence |
|---|---|---|---|
| 0–1 | `0x08000000–0x08007FFF` | bootloader code and data | reset vector; never written [T assert_s9] |
| 2 | `0x08008000–0x0800BFFF` | mode flag = the single byte at `0x08008000` | [A `0x080040B4`] |
| 3–5 | `0x0800C000–0x0803FFFF` | **primary** slot, `0x34000` bytes: header at `0x0800C000`, vector table at `0x0800C200` | [A `0x08003DEE`], erase set [T BD::test_primary_secondary_matrix] |
| 6–7 | `0x08040000–0x0807FFFF` | **staging** (secondary) slot, `0x40000` bytes: header at `0x08040000` | [A `0x08003F90`], erase set [T UM::test_happy_path_crc_mode_stages_then_copies_on_next_boot] |

Slot header: word 0 = CRC, word 1 = total length in bytes counted from the slot base. The CRC
covers `[slot+8, slot+length)`: reflected polynomial `0xEDB88320`, initial value 0, no final XOR
[A `0x08003E10` table, `0x08003E58` update]. `stockboot/image.py` implements it independently and
the bootloader accepts images it produces [T BD::test_primary_length_bounds].

## 3. State diagram

```mermaid
stateDiagram-v2
    [*] --> Init: reset
    Init --> ReadFlag: clocks, GPIO, USART1, USART2, 100 ms busy wait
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
    Blocks --> Dead: 1024-byte block (STX), model outcome, see section 6
    Dead --> [*]: power cycle (flag still 0xFF), model outcome
    App --> Window: the app's entry returns (flag untouched). Stalls at the first poll unless the app restored VTOR and the SysTick interrupt
    App --> [*]
```

Every transition is covered by a row in §4–§6.

## 4. Boot decision (flag == 0)

### 4.1 Flag semantics

| Flag byte | Behaviour | Evidence |
|---|---|---|
| `0x00` | Verify, then jump to the app. USART1 stays silent. | [T BD::test_zero_flag_boots_without_polling_the_host] |
| `0x01`, `0x5A`, `0x80`, `0xFF` | Update window; when it ends, sector 2 is erased, the flag is programmed to `0x00`, system reset; the next boot takes the flag-zero path. | [T BD::test_any_nonzero_flag_enters_update_mode_then_clears_it] |

The code compares against zero only [A `0x080040C0`]. A separate loop for a `0xFF` state with a
10-pass limit exists [A `0x08003EF6–0x08003F50`] but the state byte is forced to 1 on entry
[A `0x08003E94`], and the measured window is 100 passes for flag `0xFF` too.

Who writes the flag:

| Writer | Value | When | Evidence |
|---|---|---|---|
| v17 app, routine `0x080199F6` | `0x01` (after erasing sector 2) | then waits 200 ms and requests a system reset. Its caller `0x08011518` handles the keyword `update_fw` in the reply to the application's own `get_down` poll; preconditions and timing: **open question Q1**. | [T UM::test_stock_app_update_entry_erases_sector_2_and_writes_flag_1], [A `0x08019A24–0x08019A2A`] |
| bootloader, start of a transfer | sector 2 erased, so `0xFF` | before staging is erased | [T UM::test_happy_path…] |
| bootloader, EOT | `0x00` | before the reset | same |
| bootloader, window expiry | `0x00` | before the reset | [T BD::test_any_nonzero_flag…] |

### 4.2 Primary × staging matrix (flag = 0, measured)

`P` and `S` are two different CRC-valid synthetic images. "Brick" = endless reset loop.

| Primary ↓ / Staging → | same as primary | valid, different | corrupt | erased | CRC field 0 |
|---|---|---|---|---|---|
| valid | boot P | **copy S, boot S** | boot P | boot P | boot P |
| payload corrupt (CRC mismatch) | brick | copy S, boot S | brick | brick | brick |
| erased | brick | copy S, boot S | brick | brick | brick |
| CRC field 0, payload corrupt | **boot P unchecked** | copy S, boot S | boot P | boot P | boot P |

[T BD::test_primary_secondary_matrix — all 20 cells, including the sectors erased on each boot]

The untouched capture itself (both stock slots, flag 0) goes straight to the stock app's reset
vector with no flash operation [T BD::test_stock_slots_boot_the_stock_app]. With the flag set, an
update also replaces an *erased* primary [T UM::test_update_replaces_an_erased_primary_when_flag_is_set].

Details that matter:

- **Brick loop.** Each pass erases sectors 3, 4, 5 and requests a reset; twelve consecutive
  passes were identical. The flag sector is not touched, so the flag stays 0 and the window never
  opens. That it never ends is an inference [I]: every pass starts from reset with identical
  flash, and the result does not depend on RAM contents
  [T BD::test_deterministic_and_independent_of_ram_contents]. [T BD::test_reset_loop_wears_three_sectors_per_pass_and_never_ends] On hardware this loop
  would consume erase cycles for as long as the device is powered [I: each pass issues three
  sector-erase commands; whether the part skips already-erased sectors is not modelled].
- **Self-heal when staging holds the same image.** Primary corrupt, staging intact with the same
  CRC field: first boot erases the primary and resets (equal fields suppress the copy); second
  boot sees different fields, copies, boots. [T BD::test_corrupt_primary_heals_from_identical_staging_on_second_boot]
  This is how a stock unit, whose two slots carry the same header, survives primary corruption.
  The table's "corrupt / same" cell is the case where staging is corrupt in the same way.
- **CRC field 0 is a bypass.** A primary whose CRC field is zero is started (when no eligible
  staging image is copied over it first) without any
  integrity check [A `0x08004074`], and without a length check: lengths 0, `0x0FFF`, `0x74000`
  and `0xFFFFFFFF` all boot [T BD::test_zero_crc_field_boots_even_with_an_invalid_length]. A staging image with CRC field zero is never copied
  [A `0x08003FC8`].
- **Length bounds.** Primary: `0x0FFF` rejected, `0x1000`, `0x1001`, `0x33FFF`, `0x34000`
  accepted [T BD::test_primary_length_bounds]; the code's upper limit is `< 0x74000`
  [A `0x08004050`]. The same range is applied to the primary again right after a copy
  [A `0x08004018–0x08004022`], so a staging length of exactly `0x74000` would pass the staging
  check and fail this one (it cannot fit the slot in any case). Staging is copied only if its length is `> 0x1000`
  [T BD::test_secondary_length_lower_bound_is_exclusive] and `<= 0x74000` [A `0x08003FB0`].
- **The upper limit is larger than the slot.** A CRC-valid staging image of length `0x38000`
  is copied past the end of the primary slot into staging itself; in the model the result is the
  brick loop with both slots destroyed [T BD::test_oversize_staging_image_destroys_both_slots].
  The exact end state is model-dependent, because the copy programs cells that are not erased
  (§9); that the copy overwrites staging follows from the copy loop alone [A `0x08003FEA–0x08004006`].
  **Our packer must refuse any image longer than `0x34000` bytes including the `0x200` header.**
  v17 is `0x32204` bytes long, so the headroom over stock is `0x1DFC` bytes.

### 4.3 Hand-off to the application

Measured at the first instruction executed outside the bootloader [T BD::test_handoff_state]:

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
| Link | USART1 (PA9/PA10, AF7), divisor `0x1E6` — the MIIO link of PINMAP, 115200 baud if HSE is 16 MHz [I, as in PINMAP] | [T BD::test_handoff_state] for the registers |
| Debug text | USART2, transmit only | [T BD::test_handoff_state] |
| Poll | the bootloader sends `get_down` + CR and waits up to 100 ms for a reply | [T UM::test_window_is_100_polls…], [A `0x08004B14`] timeout argument |
| Passes | exactly 100, then flag = 0 and reset | [T UM::test_window_is_100_polls…] |
| Pass length | 105 HAL ms between polls measured without the busy loop, plus one busy loop of 714286 iterations per pass, which the bootloader's own conversion [A `0x08004116`] produces for 100 ms. About 20 s in total [I: assumes that conversion is right for the real clock]. | same test |
| Accepted reply | second space-separated token begins with `update_fw`; the first token and a trailing CR are not checked | [T UM::test_offer_needs_only_a_second_token_starting_with_the_keyword], [A `0x0800421A–0x08004246`] |
| Ignored replies | `down none`, `ok`, `error`, `update_fw` alone, a near-miss keyword | [T UM::test_replies_that_do_not_start_a_transfer] |
| On acceptance | sends a 14-byte `result` line (text at `0x080050B4`), then starts the receiver | [T UM::test_offer_needs_only…] |

Before the hand-off there is no other way to start a transfer: USART1 carries nothing on the
flag-zero path [T BD::test_zero_flag_boots_without_polling_the_host], and no GPIO input register
is read at all, on either path, with inputs presented all-low or all-high
[T BD::test_no_gpio_input_level_changes_the_flag_zero_path,
BD::test_gpio_inputs_are_not_read_in_the_update_window_either]. A complete static audit of the
init code for reset-cause or RAM-magic tests was not done: Q5.

### 5.1 Entering the window by returning from the app

`0x08003DEC` calls the app entry [A `0x08003E04`]; if that call returns, main continues at
`0x080040EC` into the same delay and update loop as for a non-zero flag [A `0x080040EC–0x08004106`].

| App behaviour before returning | Result | Evidence |
|---|---|---|
| returns at once | one `get_down`, then silence: the reply wait depends on the HAL tick, and the SysTick interrupt was switched off at hand-off. No flash activity. | [T UM::test_app_that_returns_reaches_the_update_loop_but_stalls_at_the_first_poll] |
| writes VTOR = `0x08000000`, sets SysTick TICKINT, then returns | normal window: 100 polls then flag = 0 and reset; or, when the host offers an update, a complete transfer, reset, copy, boot of the new image. The app wrote no flash. | [T UM::test_app_that_restores_vtor_and_tick_then_returns_gets_a_working_window_with_flag_zero] |

This is a test result for one stub, not a general guarantee. Conditions the stub met and a real
app must meet [I]: it returned with the bootloader's stack pointer and callee-saved registers
intact, had not touched the bootloader's RAM, left interrupts unmasked and SysTick counting, and
had not reconfigured clocks, USART1, GPIO or the SysTick reload. The stub is nine instructions
long (`stockboot/image.py`); a real one needs its own emulator test on the real bootloader (WP-2.1).

## 6. The XMODEM-like receiver (`0x080043AC`)

| Behaviour | Measured | Evidence |
|---|---|---|
| Start | erase sector 2 (flag now `0xFF`), erase sectors 6 and 7, then send `C` | [T UM::test_happy_path_crc_mode_stages_then_copies_on_next_boot] |
| Modes | XMODEM-CRC (CRC-16, polynomial `0x1021`, big-endian) first; after 32 unanswered `C` it switches to NAK and 8-bit checksum | [T UM::test_checksum_fallback_after_32_crc_requests], [A `0x080042C8`] |
| Block size | 128 bytes (SOH). Data is programmed to `0x08040000 + offset` as each block arrives, then ACK | [T UM::test_happy_path…] |
| Sequence | 8-bit, wraps: 288 blocks received in order | [T UM::test_sequence_number_wraps_past_255] |
| Bad check value, bad complement | NAK, block accepted on resend | [T UM::test_single_block_faults_are_recovered] |
| Repeated block (previous number) | ACK, not written again | same |
| Out-of-sequence block (a later number) | NAK every time, more than 40 in a row with no cancel: **no retry limit on this path** | [T UM::test_out_of_sequence_block_is_refused_without_any_retry_limit] |
| Waiting for a block | 500 ms per byte wait [A `0x08004308`]. 32 failed waits for a block start (the counter at [A `0x08004420`] also counts unexpected bytes, not only timeouts): the first time, while still in CRC mode, this switches to checksum mode [A `0x080044D4–0x080044E2`]; otherwise → three CAN, back to polling. The pass counter is *not* restarted. | [T UM::test_sender_stall_32_timeouts_then_cancel_then_back_to_polling] |
| Error budget | 25 [A `0x080043C6`], refilled by each new block. Repeats of the already-acknowledged block spend it: 24 repeats are acknowledged, the 25th is answered with a cancel. | [T UM::test_repeating_an_acknowledged_block_is_cancelled_on_the_25th_repeat] |
| CAN CAN from the sender | ACK, back to polling | [T UM::test_two_can_bytes_abort_with_an_ack] |
| EOT | erase sector 2, flag = `0x00`, ACK, system reset | [T UM::test_happy_path…] |
| Missing EOT | not needed for installation: a complete, CRC-valid staging image is installed at the next flag-zero boot anyway | [T UM::test_eot_is_not_what_installs_an_image] |
| Empty transfer (EOT at once) | staging is erased all the same; primary keeps running | [T UM::test_empty_transfer_still_erases_staging] |
| **Second transfer in one session** | the staging write offset is not reset: the retry is written after the aborted bytes and cannot validate. A retry after the bootloader has reset works. | [T UM::test_second_transfer_in_the_same_session_lands_at_the_wrong_offset] |
| **1024-byte block (STX)** | **Model outcome, with the whole packet delivered at once:** after the packet the bootloader sends nothing more — no ACK, NAK or CAN — and does no flash operation and no polling for over 30 s of HAL time; a power cycle recovers because the flag is still `0xFF`. [T UM::test_1k_blocks_silence_the_receiver] **From the code:** STX selects a `0x400`-byte receive [A `0x0800445E`], yet a good block is written with a fixed length of `0x80` [A `0x08004594`], and the packet buffer at `0x20002308` is followed `0x14C` bytes later by other RAM objects including the UART handles at `0x20002574` and `0x200025B4` [A `0x080043E2`, `0x08002E08`]. So even a "working" 1K transfer would store one eighth of the data, and the receive overwrites live RAM; what the real device does after that is unpredictable [I]. Never send STX. | as cited |
| Image size limit | none found in the receiver. More than `0x40000` bytes was **not tested**: Q4. | [A `0x08004288`] |

The receiver validates nothing about the image. Validation is the CRC check at the next boot (§4.2).

Added 2026-12-01, from running a stand-in bootloader side by side with the stock one
(`SB::` is `tests/test_standin.py`, `test_same_observable_behaviour_as_the_stock_bootloader`; see
[END_TO_END_SIMULATION.md](END_TO_END_SIMULATION.md)):

- **Order at the start of a transfer:** erase sector 2, erase sector 6, erase sector 7, and only then
  program the flag byte with `0xFF`. [T SB:: `transfer`]
- **Waits after the first block are silent.** `C` (or NAK in checksum mode) is repeated only until the
  first block has arrived. From then on a failed wait sends nothing, and the 32nd ends the transfer with
  three CAN, 16.53 s of tick time after the last acknowledgement (516.7 ms per wait, not 500), without
  the fall-back to checksum mode. [T SB:: `transfer, sender stalls`, `transfer without the end of transmission`]
- **The `result` line is 14 bytes followed by a carriage return.** [T UM::test_offer_needs_only…: the host
  script takes the line at its CR]

## 7. Power-cut behaviour (S6)

A cut is modelled as a stop immediately after the Nth flash operation **has completed**,
followed by a cold boot on the resulting flash contents with no host present. Cut points are
sampled, not exhaustive, and use one pair of synthetic images. A cut inside an erase or a
program, where real flash can be left in an indeterminate state, is **not** modelled (Q6), so
this section is supporting evidence for S6, not a proof of it.

| Phase | Cut points swept | Result | Evidence |
|---|---|---|---|
| Transfer into staging (primary = P, sending S) | first 5 and last 4 operations, plus 6 evenly spread, out of `len(S)+6` | always boots. P unless every data byte was already staged, then S. After any cut before the final flag write the flag is non-zero, so the window reopens first (100 polls). | [T UM::test_power_cut_anywhere_in_a_transfer_keeps_a_bootable_image] |
| Copy staging → primary | same sampling, out of `len(S)+3` | always ends in S within two boots | [T UM::test_power_cut_anywhere_in_the_copy_ends_with_the_new_image] |
| Erase of a CRC-bad primary, staging holds the same image intact | after each of the 3 erases | heals to P | [T UM::test_power_cut_while_erasing_a_bad_primary_still_heals_from_staging] |

Why the copy is restartable: staging is not modified by the copy
[T BD::test_primary_secondary_matrix, staging marker assertion], and a partly written primary
either has a different CRC field (copy again) or the same field and a bad CRC (erase, reset, copy).

What this does **not** cover: an image that is CRC-valid and does not work. The bootloader will
copy it and start it at every boot. From there only the app can reopen the window (§1 item 2).

## 8. Consequences for the rewrite

Facts above; this section is the architect's reading and needs owner decisions where marked.

1. **D3 is live.** The bootloader by itself offers no recovery for a CRC-valid but broken app.
   Options to put to the owner, none decided here:
   (a) accept SWD as the only recovery and gate releases on the Renode update-entry test (S6 as written);
   (b) add a minimal "boot attempt" stage at the very start of our image that, when the previous
   boots did not reach a healthy mark, restores VTOR and the SysTick interrupt and **returns to
   the bootloader** (§5.1). That turns a boot-looping app into a 20 s update window with no flash
   write by the app. It must run before anything disturbs the bootloader's stack, RAM, clocks or
   USART1, and it must itself be trivially correct and covered by an emulator test on the real
   bootloader;
   (c) the same stage setting the flag and resetting instead (stock protocol, one sector-2 erase
   per attempt);
   (d) option B of the plan (our own second-stage loader inside the primary slot).
2. **Never ship an image that fails its CRC or exceeds `0x34000` bytes**, and never leave the
   primary invalid without a valid, different staging image: the stock response is the erase loop.
   `xtask pack` must enforce length, non-zero CRC and vector placement; the ESP32 must verify the
   same before the first byte is sent.
3. **ESP32 sender rules**: XMODEM-CRC, 128-byte SOH blocks only, never STX; answer `get_down`
   within the 100 ms wait; at most one transfer per bootloader session — after any abort wait for
   the bootloader to reset and re-enter; do not rely on a retry limit in the receiver; treat
   "offer accepted" as the point of no return for staging (it is erased at once).
4. **Rollback to v17 means sending v17 again.** Staging cannot hold a fallback image: any valid,
   different staging image is installed at the next boot. The owner's v17 slot image must exist
   before the first write (hard stop in SITE_PLAN §3 stands).
5. **S9 wording.** The update entry *requires* erasing sector 2 and programming `0x08008000`;
   both the stock app and the bootloader do it. S9 should read "sectors 0–1 are never written;
   in sector 2 only the stock flag protocol (erase sector, program the one byte) is allowed".
6. **S3 wording.** "IWDG on in bootloader" cannot be met with the stock bootloader: it never
   starts or feeds IWDG. If the hardware-watchdog option bit were set the 20 s window and the
   multi-second copy could not complete on a watchdog nobody feeds [I]; the option bytes are
   not in the capture (Q3). Our app must tolerate entry with IWDG off and must not enable any
   watchdog that survives into the bootloader.
7. **App start-up (WP-2.1/2.2)**: set MSP, mask and clear NVIC, reset the peripherals the
   bootloader leaves enabled, reprogram clocks and SysTick (§4.3; cleanup implemented with
   clock failure limits in [HANDOFF.md](HANDOFF.md)).

## 9. Model limits

From `sim/stock-bootloader/README.md`; each bounds the [T] claims above.

- Time: HAL ticks are counts of modelled SysTick exceptions; busy loops are counted in
  iterations. Ticks are delivered at basic-block boundaries, never nest, and all but one of the
  ticks falling inside a fast-forwarded busy loop are dropped. Most tests shorten the tick
  period 50-fold (`tick_scale`); a transfer gives the same flash operations at scale 1
  [T UM::test_timing_scale_does_not_change_what_a_transfer_does_to_flash]. No cycle-accurate or
  wall-clock claim is made anywhere in this document.
- Exceptions: entry and return are hand-modelled (8-word frame, stack alignment); the core's
  internal exception state is not. Only SysTick is ever raised.
- Flash: operations are atomic and instantaneous (BSY never reads set); no torn erase or
  program, no erase failures, no write protection, no option bytes; PSIZE and alignment are not
  checked. Programming a cell that is not erased stores the AND and sets an error flag, which
  the real part may do differently — so every scenario except the oversize-image one also
  asserts that no program was rejected or stored a value other than the one written
  (`assert_exact`), i.e. those results do not depend on that simplification.
- UART: no baud, framing, noise or overrun modelling; the host answers instantly and whole
  packets arrive at once.
- "Boots X" is judged by reaching X's reset vector with the slot equal to X; the synthetic apps
  do nothing, so nothing is claimed about a real application starting correctly.
- Interrupts: only SysTick is delivered. The four NVIC lines the bootloader enables never fire
  in the model. The peripheral set touched is asserted [T BD::test_peripherals_touched_are_the_modelled_set].
- One capture of one unit. Other units or bootloader revisions may differ.
- Results do not depend on initial RAM contents, on the busy-loop fast-forward, and are
  deterministic [T BD::test_deterministic_and_independent_of_ram_contents,
  BD::test_busy_loop_fast_forward_does_not_change_the_result].

## 10. Open questions (not guessed)

| # | Question | Why it matters | How to close |
|---|---|---|---|
| Q1 | **Partly answered.** The caller `0x08011518` of the v17 routine `0x080199F6` is reached through the application's table of commands: its entry is the keyword `update_fw`, matched against the reply to the application's own `get_down` poll. The routine sends nothing itself, so the first answer a sender sees is the bootloader's `result` line, after the reset. Still unproven: any precondition (fan running, door), whether a carriage return must follow the keyword, and every timing. | Parity for our update entry; whether stock refuses updates in some states | Trace the RTOS thread/command tables in the app; or capture a stock OTA on the UART (WP-0.4) |
| Q2 | Real duration of the window and of the 500 ms / 100 ms timeouts on hardware. | ESP32 sender timing | UART capture of a stock unit entering update mode |
| Q3 | Option bytes: RDP level, write protection of sectors 0–2, hardware-watchdog bit, BOR. | S8/S9; whether IWDG can run in the bootloader; whether SWD recovery is possible at all | Owner reads option bytes with CubeProgrammer (read only) |
| Q4 | Receiver behaviour when more than `0x40000` bytes are sent (write past the end of flash). | Sender must never do it; knowing the failure mode is secondary | Not answerable by this model (it has no memory above `0x0807FFFF`); needs the part's behaviour for that address |
| Q5 | Does init test a reset cause (RCC_CSR) or a RAM magic value that could force update mode? GPIO inputs are ruled out by test (none is read); RAM contents are ruled out for the tested paths; a full static audit of `0x08003A1C` and its callees was not done. | A hidden entry would change D3 | Static audit of the init call graph |
| Q6 | Torn flash operations: cut during a sector erase or a byte program. | S6 completeness | Extend the flash model with partial erase/program states |
| Q7 | Reply latency tolerance: the 100 ms receive asks for `0x800` bytes [A `0x08004B14`]; a reply that arrives late or split across two polls was not tested. | ESP32 task timing | Emulator test with delayed host bytes |
| Q8 | Behaviour of the real stock bootloader inside Renode with a synthetic app (plan item "if cheap"). Not done in this run. | Second, independent emulator for S6/S9 tests in WP-2.1 | Port the scenario builder to a Renode test once the F4 flash controller model is confirmed |
| Q9 | Does the bootloader behave the same when entered by the app's reset with peripherals in an arbitrary state? Only cold-boot register state was modelled. | Update entry from our app | Covered if the app requests a system reset (peripherals reset); note for WP-2.1 |

## 11. Review record

Authoring note: The Codex worker could not execute Unicorn in its sandbox (two failed attempts), so
the harness, tests and this document were written by the orchestrator. Both reviews were
therefore done by the Codex worker, in two separate fresh threads with different scopes. Both returned **reject** on the first pass; every finding and its
disposition:

| Review | Finding | Disposition |
|---|---|---|
| A (document vs disassembly) | BLOCKER: the flag is not the only route — a returning app entry falls into the update loop | Confirmed by two new tests; §1, §3, §5.1, §8 rewritten |
| A | MAJOR: zero CRC field succeeds even with an invalid length | New test; diagram and §4.2 corrected |
| A | MAJOR: post-copy branches missing from the diagram | Diagram and §4.2 corrected |
| A | MAJOR: the `0x19` budget is used; repeats of an acknowledged block exhaust it | New test (25 repeats); §6 row added |
| A | MAJOR: STX conclusion was model-specific | §6 row split into model outcome and code facts |
| A | MINOR: the `0x20` count is not only timeouts; `CTRL = 0x5` attribution | §6 and §4.3 reworded |
| A | Not completed by the reviewer: full init audit, every [A] citation | Left open as Q5; GPIO part closed by test |
| B (harness and tests) | BLOCKER: power-cut evidence covers only cuts between atomic operations | §1 item 5 and §7 now say S6 is not fully demonstrated; Q6 |
| B | MAJOR: flash model simplifications; guest could read stale data after an inexact program | Fix-ups now applied at the next basic block; `assert_exact` proves no inexact or rejected program occurred in every scenario but one; limits in §9 |
| B | MAJOR: one-byte image marker and loose "app entered" oracle | `which()` compares whole images; entry address asserted against the vector; "boots" defined |
| B | MAJOR: reset-loop detection is not a proof of non-termination | Worded as inference with its basis |
| B | MAJOR: exception model (alignment, EXC_RETURN match, tick handling, scaling) | Stack alignment and exact EXC_RETURN match added; scale-1 comparison test; limits in §9 |
| B | MAJOR: 1K-block test weaker than the claim | Claim narrowed |
| B | MINOR: S9 check ignored rejected writes | Rejected attempts are now events and are checked |
| B | MINOR: fresh-session retry test sets the flag directly | The test now replays, on the flash model, the operations measured from the stock app's update entry |
| B | MINOR: leak-check limits | Stated in the harness README |

Confirmation pass (same two threads): **both "accept with changes"**. A: repeat
count off by one (24 acknowledged, 25th cancels), diagram to mark STX as a model outcome, show
the CRC→checksum fallback and the post-copy length condition, list return-path prerequisites.
B: stub length (nine instructions), oversize result model-dependent, S9 check to include
rejected attempts and locked erases, connect the fresh-session retry to the measured entry,
CI path filter. All applied in the following commit. Reviewer A states that its audit of the
full init call graph and of every [A] citation is incomplete (Q5 stays open); reviewer B could
not execute the stock-dependent tests (sandbox) and asks that S6 stay open for torn operations (Q6).
