# 3H bootloader and packed-image tests

This Python harness uses Unicorn to model the Cortex-M4, memory, flash
controller, serial peer and SysTick of the AC-M6-B01. It can exercise the
[3H stand-ins](../standin/README.md), a locally packed Rust application
and, when supplied separately, a private 3H flash capture. The repository
contains no manufacturer firmware. All tests run locally in memory and
require no device connection.

The [bootloader reference](../../docs/STOCK_BOOTLOADER.md) documents the
observed 3H behaviour. The [CortexSim scenarios](../cortexsim/README.md) cover the
five application builds. Elite, 4, 4 Pro and Smartmi have separate
[image formats](../../docs/IMAGE_FORMAT.md) and do not use this harness.

## Run locally

Use an active Python 3.11 virtual environment and the Arm tools described
in [local validation](../../docs/LOCAL_VALIDATION.md). The following
commands start at the repository root and include the synthetic images
and the 3H application. [Dependencies](requirements.txt) are pinned by hash.

```sh
python3 -m pip install --require-hashes --no-deps -r sim/stock-bootloader/requirements.txt
(cd mcu && cargo xtask pack)
(cd sim/standin && cargo build --release --locked)
(cd sim/stock-bootloader && AP3H_EVIDENCE_SEARCH=0 python3 -m pytest -q -rs)
```

`pytest -rs` shows why tests skipped. For a minimal check of the Python
models alone, run the following after installing the dependencies.

```sh
(cd sim/stock-bootloader && python3 -m pytest -q tests/test_models.py)
```

The [fixtures](tests/conftest.py) select inputs independently. Paths below
are relative to the repository root unless supplied through the environment.
Use absolute paths for overrides if invoking pytest from different directories.

| Input | Default | Override and missing-input behaviour |
| --- | --- | --- |
| 3H packed slot | `mcu/target/pack/app-3h.slot.bin` | `AP3H_PACKED_IMAGE`. Tests needing an absent slot skip. |
| Matching release ELF | `mcu/target/mb3/thumbv7em-none-eabihf/release/purifier` | `AP3H_PACKED_ELF`. Update-entry cases skip if the default is missing and fail for a missing explicit override. |
| Stand-in ELFs | `sim/standin/target/thumbv7em-none-eabihf/release/` | `AP3H_STANDIN_DIR`. Missing default images skip dependent tests. A configured directory missing a required image fails. |
| Private 512 KiB 3H flash capture | Optional | `AP3H_STOCK_FLASH` or `AP3H_EVIDENCE_DIR`. A configured missing file or bundle fails. |

### Optional capture

[Evidence lookup](stockboot/evidence.py) checks the direct flash file,
then the bundle root, then `.evidence/` from the harness directory up to
the repository root. `AP3H_EVIDENCE_SEARCH=0` disables only the automatic
directory search. Explicit overrides still apply. Without any capture,
tests marked `stock` skip. See [CI coverage](../../docs/CI.md) for what runs
without private inputs.

Most stock scenarios use only the first 32 KiB of the capture (sectors
0 and 1) and construct the slots and flag synthetically. The original slot
startup and isolated original application entry cases use the full capture.
Keep capture files outside version control. Test failures should report
offsets, counts or digests without printing captured bytes.

## Test coverage

| Tests | Behaviour |
| --- | --- |
| [Models](tests/test_models.py) | Evidence selection, synthetic images, CRC, flash operations and RAM retention |
| [Stand-ins](tests/test_standin.py) | Shared loader scenarios, handoff and window timing, synthetic application and optional side-by-side comparisons |
| [Boot decision](tests/test_boot_decision.py) | Mode flag, primary/staging combinations, reset behaviour, [handoff](../../docs/HANDOFF.md) and peripheral use |
| [Update receiver](tests/test_update_mode.py) | MIIO polls, XMODEM responses, retries, transfer and copy interruptions, original application's flag operation |
| [Packed image](tests/test_packed_image.py) | Length, CRC and startup vectors. With the loader, primary and staged boot, stack restoration, interrupt masking and clock cleanup. |
| [Boot attempts](tests/test_boot_attempt.py) | [Retained boot record](../../docs/BOOT_ATTEMPT.md), healthy mark and return to the update window |
| [Fault reset](tests/test_fault_reset.py) | Early handler entries, [stop and reset ordering](../../docs/FAULT_STOP.md), post-mark halt and consecutive failed starts |
| [Update entry](tests/test_update_entry.py) | Match the entry symbol against the packed slot, then check [flag writes and restart](../../docs/UPDATE_ENTRY.md) with the captured loader |

The local [capture comparison](tools/leakcheck.py) checks this harness,
the [stand-in sources](../standin/), the [stock loader reference](../../docs/STOCK_BOOTLOADER.md)
and [end-to-end simulation document](../../docs/END_TO_END_SIMULATION.md).
It compares selected 12-byte windows and hexadecimal byte sequences,
reporting file names and offsets. It cannot establish that every possible
representation of captured material is absent.

## Model boundaries

- [Machine](stockboot/machine.py) counts one virtual unit per two bytes of
  executed code. These units do not measure processor cycles. Its
  [registers](stockboot/registers.py) are a file of their own. SysTick
  supplies millisecond ticks. `tick_scale` shortens the instruction interval
  between ticks. A fast-forwarded busy loop delivers one SysTick and has a
  separate comparison against execution without that shortcut.
- The model delivers SysTick exceptions only. `wfi` advances to the next
  tick or the run limit when interrupts are off. Direct fault-handler entry
  bypasses exception stacking. A handoff observation establishes that
  control reached the application entry, without exercising all its tasks.
- [Flash](stockboot/flash.py) records ordered operations. A simulated
  power cut occurs between atomic operations. No test reproduces a torn
  physical erase or program operation, option bytes or hardware watchdog
  configuration.
- The [serial host](stockboot/host.py) provides poll replies and a simulated
  sender. Receive buffering is unbounded, so line noise and UART overrun
  are outside the model. The [image builder](stockboot/image.py) and
  [ELF loader](stockboot/standin.py) supply deterministic synthetic inputs.
