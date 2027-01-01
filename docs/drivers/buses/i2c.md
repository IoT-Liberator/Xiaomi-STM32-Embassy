# I2C buses

All five OLED boards use [one blocking master](../../../mcu/crates/drivers/i2c-v1/src/master.rs) for
their controllers. The [bus driver](../../../mcu/boards/purifier-boards/src/drivers/i2c.rs)
connects that master to the selected peripheral and switches the pins to GPIO
during recovery. See the pin maps for
[3H](../../boards/purifier/ac-m6-b01.md), [Elite](../../boards/purifier/meb1-board.md), [4](../../boards/purifier/mb5-board.md),
[4 Pro](../../boards/purifier/ac-m15-sc-b01.md) and [Smartmi](../../boards/purifier/za1-board.md).

| Model | Settings memory, tag reader | Climate sensor | Touch keys |
|---|---|---|---|
| 3H | I2C1 | I2C1 | I2C3 |
| Elite | I2C1 | I2C3, optional [gas probe](../sensors/climate.md) at `0x58` (population unconfirmed) | I2C3 |
| 4 | I2C1 | I2C1 | — |
| 4 Pro | I2C2 | I2C2 | — |
| Smartmi | I2C1 | I2C2, with the gas sensor | — |

The board declaration groups the controller, pins and electrical limit
with each device and its selected seven-bit address. Compare the
[Elite declaration](../../../mcu/boards/purifier/meb1_board.rs) with the
[shared 3C schematic](../../../mcu/boards/purifier/three_c.rs) and the
[4 Lite declaration](../../../mcu/boards/purifier/rmb1_board.rs).
Device timing and supported addresses come from the component constraints.

The [I²C resolver](../../../mcu/crates/bus-config/src/i2c.rs) combines the
peripheral clock with the board limit and the slowest declared
[device](../../../mcu/crates/drivers/timing.rs) on the bus. Elite I²C1 runs
at 400 kHz. Its separate I²C3 runs at 100 kHz for the climate sensor, touch
controller and optional gas probe. All other purifier buses use 100 kHz.
A device capable of Fast mode cannot raise the rate of a shared bus on
its own.

The master sets a 5 ms deadline after the bus is free. It checks that
deadline while waiting for a missing register flag. Waiting for the bus,
recovery and interrupt latency can add to the time seen by the caller.

## The end of a read

A device sends another byte after each ACK. Withdrawing ACK too late
can leave SDA low and prevent STOP. For the last three bytes, the
controller stretches the clock while the master changes ACK. A
two-byte read needs two register accesses without an interrupt between
them. For a one-byte read the master clears ACK before releasing the
clock, then reads that byte. The previous STOP must finish before the
next transfer starts.

## A blocked bus

A transfer that finds the bus taken for 200 µs, or that does not go on, frees it. So
does the first one after a fault in between:

1. The controller goes off, and the pins become outputs.
2. SCL gets up to nine clocks, until the device lets SDA go.
3. A START, one bit and a STOP bring every device to its beginning. They move both lines
   even if these are high: the input filter of an STM32F1 can keep a low level that is long
   gone, and only an edge ends that.
4. The controller is reset and gets its clock settings again.

A transfer that had not begun then goes out. One that broke off fails and is tried
again by its caller: the climate sensor every second, a setting until it is confirmed. A line that is held from before the start is
freed before the settings are read, which are tried three times. An address without an
answer is not a fault of the bus.

If the line stays low for good, the unit runs on without what is on that bus.
[`91:3`](../../protocols/service-91/README.md#faults-and-identity) names the sensor and the settings
memory. Settings that could not be read are not written over.

## 3C and 4 Lite

The [polling loop](../../../mcu/apps/purifier/src/runtime/cooperative/mod.rs) advances
each STM32F0 transfer in steps. Both 3C profiles use I2C2 for the
[settings EEPROM](../storage/eeprom.md#3c-and-4-lite). 4 Lite uses I2C1 for
storage and I2C2 for [climate](../sensors/climate.md#polling-and-recovery).
The [clock tree](../../architecture/clock-tree.md#stm32f030) describes
how each bus derives Standard-mode timing.
A failed EEPROM transfer disables writes until reboot. A climate timeout
or NACK resets that peripheral and schedules another sample one second
later. The OLED clock-pulse recovery sequence above does not run here.
[Storage](../../../sim/cortexsim/tests/segmented/storage.rs) and [climate](../../../sim/cortexsim/tests/segmented/climate.rs)
scenarios exercise these paths with simulated devices.

## Tests

- [Host tests](../../../mcu/crates/drivers/i2c-v1/tests/master.rs) run reads of one to nine
  bytes with random delays of up to 3 ms before any register access.
- The simulation [blocks each bus](../../../sim/cortexsim/tests/functions/update_and_recovery.rs)
  of each OLED model while it runs. The startup case holds the first bus in the
  model's list before loading settings. The simulation also
  [holds a line for good](../../../sim/cortexsim/tests/sensor_bus.rs), and stops the core in the
  middle of transfers.
- [Startup scenarios](../../../sim/cortexsim/tests/sensor_bus.rs) hold all
  buses before startup, including the case where SDA stays low. They
  require zero resets, a host reply and a healthy mark within 1 s of the
  unobstructed case. After the mark, sampled intervals without CPU sleep
  must stay below 75 ms in the simulator.
- On one 4 Pro the climate sensor had stopped answering. It answered again after the update
  to this driver. Whether the steps above freed the bus or the restart through the loader
  did is not known. Nothing else here has been tried on a unit.
