# Stock update entry

One request leads here:

- **MIIO `down update_fw`** (the stock path, used by an unmodified ESP32 to install any MCU image,
  including a return to the stock firmware). The application answers a `get_down` poll that
  returns `down update_fw` by going quiet on the UART: it sends nothing more, because the stock
  bootloader, not the application, answers the sender (`result "ready"`, then XMODEM). The fan
  demand drops to zero at once. The entry below runs at the first standstill reading, and at the
  latest `MIIO_UPDATE_STOP_MAX_MS` (1 s) after the request. The stock application waits about
  250 ms and does not look at the fan; the stock ESP32 offers the update again to the bootloader
  once it polls. A `down update_fw` with extra words, or outside a poll, is ignored.

This entry waits for a stopped drive and a placeholder 500 ms tach quiet interval before handover. It runs on the 3H's STM32 (2026-12-11: MCU updates and the return to the stock MCU firmware went through it). The stock fan precondition is unknown (STOCK_BOOTLOADER Q1), so the precautions themselves are not measured.

The application masks interrupts using PRIMASK, stops the fan clock and applies the brake in the brake variant, then erases sector 2 and programs the single mode flag byte to 0x01. It requests reset even if a bounded flash wait fails. Erase can exceed the 20 ms supervisor deadline: masking its interrupt avoids a permanent deadline-handler halt, while the hardware gate still closes the fan clock. S9 permits only this flag protocol in sector 2 and forbids writes to sectors 0–1.

With an initially zero flag, a power cut before erase leaves zero and the old image starts. After a completed erase, 0xFF opens the update window; the stock bootloader then clears the flag and the old image starts again. After programming, 0x01 opens the window. Cuts during erase or programming are not modelled.

## Tests

`sim/stock-bootloader/tests/test_update_entry.py` runs the packed entry after the stock loader's hand-off:

- `test_our_entry_does_the_stock_flag_protocol_and_the_loader_opens_its_window` checks the flag writes, reset, polling, and silent-window return to the image.
- `test_an_image_offered_after_our_entry_is_installed` checks staging, copying, and booting an offered image.
- `test_power_cut_points_of_our_entry` checks reboots before erase, after erase, and after programming.

`sim/renode/tests/update.robot` exercises the MIIO request (fan stopped, the hand-over only after the standstill quiet interval, nothing sent after the request, flag byte only, reset) in the Renode model, for an extended and a stock host. The stock-loader emulator models flash operations as atomic and instantaneous; it cannot simulate a torn erase or program (see [STOCK_BOOTLOADER.md §9](STOCK_BOOTLOADER.md)). Neither model establishes hardware behavior.

A requested update hand-over marks the boot healthy before the flag operation, giving the next image its full attempt count.

## Review record and known limits

Reviews: the orchestrator's review of each layer, and two passes of an independent Codex review of the branch.

| Finding (pass) | Resolution |
|---|---|
| Standstill was not rechecked after `Finish` (1) | Fixed: the state machine falls back to `Idle`/`Unsafe` until the hand-over is due; host tests |
| Standstill could change during the last waits before the entry (2) | Fixed: the link task takes a fresh reading after the flush and the 5 ms wait and enters only if the hand-over is still due |
| Link loss kept the fan held until the update timers (1) | Fixed: link down in `Preparing`/`Ready` aborts; host tests and the Renode test "Link Loss While Ready Ends The Hold And The Fan Resumes" |
| The Ready time-out test passed through the link-loss path (2) | Fixed: the test keeps the link up for the whole wait and requires the `Idle`/`Timeout` status |
| A blocking log flush before the entry could hold an accepted hand-over (2) | Fixed: no flush on that path. The log statement itself can still block with a blocking transport (PROGRESS.md "Waiting on owner") |
| The hand-over delay starts when the frame carrying the acknowledgement is produced, not when it has left the UART (1, 2) | Kept. The driver is flushed and 5 ms pass before the entry; if a write fails the acknowledgement can be lost, which the host procedure covered (the binary link, removed on 2026-12-09; the MIIO path sends nothing) |
| A flash operation that never completes prevents the reset (1, 2) | Not fixed, see below |

The entry runs from flash. A flash operation that never completes can stall the processor with interrupts masked, with nothing to reset it. No watchdog that survives into the stock bootloader may be enabled (S3); the stock application uses the same controller in the same way. The fan clock is already stopped. A power cycle finds either an erased flag sector or the flag set, and the bootloader opens its window in either case, as in the cut cases above. A RAM-resident erase routine would allow a timeout reset to run but would not itself remove the hang; it remains a candidate pending hardware evidence that it matters.

A fault during the entry halts, also when the update was requested before the healthy mark: the entry clears the
boot-attempt count first, and a fault handler resets only on a count of 1 to 3 ([BOOT_ATTEMPT.md](BOOT_ATTEMPT.md)).
The fan clock is stopped before; after a power cycle the bootloader opens its window if the flag sector is erased or
the flag is set. Not tested.
