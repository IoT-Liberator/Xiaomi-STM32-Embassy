# Firmware update requests

The MCU polls the host with `get_down`. An exact `down update_fw`
reply stops normal MIIO traffic and removes fan demand. The application
ignores an unsolicited command or a command with extra words. See
[the link service](LINK_SERVICE.md) for normal polling.

| Controller | After the request |
| --- | --- |
| 3H | The MCU waits for standstill or the one-second limit, writes the boot flag and resets. The stock loader polls the sender. |
| Elite, 4, 4 Pro and Smartmi | The simulator stops the motor and stays silent until reset. It does not erase flash or enter a loader. |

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
- [Other models](../sim/cortexsim/tests/products.rs) boot a verified
  payload, restore saved power, receive the request and verify a stopped
  timer and unchanged word at the 3H flag address.
