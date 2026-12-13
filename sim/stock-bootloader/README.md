# Stock bootloader emulation (WP-0.5)

Runs the **unmodified** stock bootloader of the AC-M6-B01 board (STM32F412) in Unicorn and pins
its behaviour down with tests. The findings are written up in
[`docs/rust-rewrite/STOCK_BOOTLOADER.md`](../../docs/rust-rewrite/STOCK_BOOTLOADER.md); every
claim there names a test in this directory or a bootloader address.

Everything here is our own code. The bootloader itself is **not** in the repository: tests read
sectors 0–1 from the owner's private flash capture at run time and build every other part of the
flash image (slots, flag) synthetically.

| File | Purpose |
|---|---|
| `stockboot/machine.py` | Cortex-M4 machine: flash, RAM, MMIO models, SysTick exceptions, virtual time, reboot, power cut |
| `stockboot/flash.py` | STM32F412 flash controller and sector map, with an event log |
| `stockboot/image.py` | Slot header, CRC, synthetic application images, scenario flash builder |
| `stockboot/host.py` | The ESP32 side: MIIO poll replies and an XMODEM sender with fault injection |
| `stockboot/evidence.py` | Finds the private capture |
| `stockboot/standin.py` | Finds, loads and packs the stand-in images of `sim/standin` |
| `tests/test_boot_decision.py` | Flag semantics, primary × secondary matrix, hand-off state, watchdog |
| `tests/test_update_mode.py` | Update window, XMODEM receiver, power-cut sweeps, the app's update entry |
| `tests/test_standin.py` | The stand-in bootloader of `sim/standin`: the stock bootloader's test bodies run on it; with the capture, both side by side |
| `tools/leakcheck.py` | Proves no file here, in `sim/standin` or in `sim/e2e` contains a 12-byte window of the private image |

## Running

```sh
python -m venv .venv && .venv/bin/pip install --require-hashes --no-deps -r requirements.txt
.venv/bin/python -m pytest -q          # about 3 minutes with the bundle, under a second without
```

`requirements.txt` is hash-pinned and generated from `requirements.in`.

Finding the capture: `AP3H_STOCK_FLASH` (path to the 512 KiB image), else `AP3H_EVIDENCE_DIR`
(bundle root), else `.evidence/` in this directory or a parent up to the repository root.
`AP3H_EVIDENCE_SEARCH=0` turns the upward search off. Without a capture the `stock` tests
**skip**; a variable that points at something missing is a **failure**, so a typo cannot pass
as a skip. CI has no capture: it runs the model tests and skips the rest.

The stand-in tests need the images of `sim/standin` (`cargo build --release` there, or
`AP3H_STANDIN_DIR`); without them they skip, and a configured directory without them is a failure.
The workflow `End-to-end update simulation` builds them and runs `tests/test_standin.py`.

## Rules

- Never commit bytes, instructions, disassembly or strings from the stock image. Facts
  (addresses, lengths, register values, public protocol keywords) are fine.
- Test failures must not print stock bytes; assert on addresses, counts and hashes.
- Nothing here talks to hardware.

## Model limits (read before trusting a result)

- Virtual time counts executed code bytes / 2 ("units"), not CPU cycles. Millisecond figures are
  HAL ticks as counted by the bootloader's own SysTick handler. `tick_scale` shortens the tick
  period in units so that timeouts cost fewer emulated instructions; tick counts are unaffected.
- The busy loop at `0x0800410C` is fast-forwarded; one test runs it for real and compares.
  During a fast-forward only one SysTick is delivered.
- Flash operations are instantaneous and atomic. A power cut lands *between* operations; a torn
  sector erase or a half-programmed byte is not modelled.
- UART receive has an unbounded queue: overrun and line noise are not modelled. Baud rate and
  pins are read from register writes, not exercised.
- `wfi` skips virtual time to the next SysTick exception, or to the end of the run when its interrupt is
  off. The stock bootloader executes none; the stand-in waits this way.
- Only SysTick is delivered as an exception. The bootloader enables four NVIC lines (DMA) but
  no modelled peripheral raises them; `test_peripherals_touched_are_the_modelled_set` fails if
  it starts using a peripheral the model does not know.
- `tools/leakcheck.py` finds raw 12-byte windows of the image and runs of hex pairs. It cannot
  find shorter excerpts, re-encoded bytes or paraphrased disassembly; review still applies. It
  needs the bundle, so it runs locally, not on CI.
- Option bytes, RDP/WRP and the hardware watchdog option are outside the capture and the model.
