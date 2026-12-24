# Firmware update requests

The MCU polls the host with `get_down`. An exact `down update_fw`
reply stops normal MIIO traffic and removes fan demand. The application
ignores an unsolicited command or a command with extra words. Only the 4 Pro
also takes `down update_fw auto` and `down update_fw force`. See
[the link service](LINK_SERVICE.md) for normal polling.

| Controller | After the request |
| --- | --- |
| 3H | The MCU waits for standstill or the one-second limit, writes the boot flag and resets. The stock loader polls the sender. |
| Elite, 4, 4 Pro and Smartmi | The simulator stops the motor and stays silent until reset. It does not erase flash or enter a loader. The 4 Pro can be [built to do so](#4-pro). |

This request updates the MCU. The [percentage screen](UI_GALLERY.md#update-progress)
shows progress for a separate ESP32 update. A transfer of the MCU firmware
itself has no percentage.

## 3H handoff

The [link controller](../mcu/crates/link-service/src/front.rs) waits for
the first standstill indication after the request, up to
`MIIO_UPDATE_STOP_MAX_MS` (1 s). The standstill heuristic uses a stopped
drive and 500 ms without tachometer pulses. Reaching the time limit does
not prove the rotor is stationary.

[The entry routine](../mcu/boards/board-3h/src/update_entry.rs) masks
interrupts, stops the clock and applies the brake if configured. With
the supervisor interrupt masked, the timer gate can still close. The
routine erases sector 2 and programs the single flag byte at `0x08008000`
to `0x01`. **Only successful read-back without flash errors clears the
[boot-attempt counter](BOOT_ATTEMPT.md).** A reported failure still
leads to a reset, and unsuccessful attempts remain counted.

The application sends no acknowledgement. The ESP32 repeats its offer
when the [stock loader](STOCK_BOOTLOADER.md) polls. That loader answers
and receives the transfer. This path has also been used on a 3H to
restore the original MCU firmware.

## 4 Pro

The `stock-loader` feature of [app-purifier](../mcu/apps/app-purifier/Cargo.toml)
adds the [hand-over](../mcu/boards/purifier-ports/src/board/loader.rs).
`cargo xtask pack --board vb4 --unit` builds with it and refuses an ELF without.
The packed file then contains the text `vb4 stock-loader`. Every other build
leaves it off.

On one 4 Pro with its original ESP32 firmware the loader took an image built
with this feature, and later the original image from it, both over `miIO.ota`
with `mcu_url`. The hand-over after failed starts, and a power cut between
erase and write, have not been tried on a unit. **An installed application
without this feature can be replaced only over SWD.**

With the feature the controller stops the fan, waits for standstill or one
second and masks interrupts. It erases the 2 KiB page at `0x08007800`, below the
application, programs `01 ff ff ff` there and resets. The 3H's flag address would
hit the application's vector table. On request, only a mark that reads back
clears the count of failed starts. After three failed starts the same hand-over
follows by itself. The count begins again there, so a mark that could not be
written leads to three more starts. A start without any answer from the host
for 60 s counts as failed.

## Interruption and coverage

With an initially clear flag, loss of power before erase leaves the
existing application selected. After a completed erase (`0xff`) or
successful programming (`0x01`), the loader opens its update window.
The emulator models cuts between operations. It cannot establish the
result of a partially completed erase or program. The entry runs from
flash. A flash stall that prevents instruction execution can also
prevent the timeout and reset.

- [Unicorn tests](../sim/stock-bootloader/tests/test_update_entry.py)
  cover the flag writes, reset, offer, installation and interruption points.
- [3H simulation tests](../sim/cortexsim/tests/update.rs) exercise both
  ordinary and extension-aware hosts.
- [4 Pro start tests](../sim/cortexsim/tests/pro.rs) check the page, its
  neighbours, the order of fan stop, erase and reset, and failed starts.
- [Other models](../sim/cortexsim/tests/products.rs) boot a verified
  payload, restore saved power, receive the request and verify a stopped
  timer and unchanged word at the 3H flag address.
