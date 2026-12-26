# I2C buses

All five boards use [one blocking master](../mcu/crates/drivers/i2c-v1/src/master.rs) for
their controllers. The [bus driver](../mcu/boards/purifier-boards/src/drivers/i2c.rs)
connects that master to the selected peripheral and switches the pins to GPIO
during recovery. See the pin maps for
[3H](PINMAP_AC-M6-B01.md), [Elite](PINMAP_MEB1.md), [4](PINMAP_MB5.md),
[4 Pro](PINMAP_VB4.md) and [Smartmi](PINMAP_ZA1.md).

| Model | Settings memory, tag reader | Climate sensor | Touch keys |
|---|---|---|---|
| 3H | I2C1 | I2C1 | I2C3 |
| Elite | I2C1 | I2C3 | I2C3 |
| 4 | I2C1 | I2C1 | — |
| 4 Pro | I2C2 | I2C2 | — |
| Smartmi | I2C1 | I2C2, with the gas sensor | — |

A transfer takes 5 ms at most, then it is an error for its caller.

## The end of a read

A device sends one byte more for every byte that is acknowledged. If the last
acknowledge is withdrawn too late, it can hold SDA low afterwards, and no STOP is
possible. The master takes the last three bytes while the controller stretches the
clock, so an interrupt of any length in between does no harm. Two bytes need two
register accesses without an interrupt between them. A single byte is refused before
it begins. A transfer starts only when the STOP of the one before is through.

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
[`91:3`](MIIO_EXTENSIONS.md#faults-and-identity) names the sensor and the settings
memory. Settings that could not be read are not written over.

## Tests

- [Host tests](../mcu/crates/drivers/i2c-v1/tests/master.rs) run reads of one to nine
  bytes with random delays of up to 3 ms before any register access.
- The simulation [blocks each bus](../sim/cortexsim/tests/functions/update_and_recovery.rs)
  of each model while it runs and before it starts. It
  [holds a line for good](../sim/cortexsim/tests/sensor_bus.rs), and stops the core in the
  middle of transfers.
- A start with a blocked bus [is not a failed one](../sim/cortexsim/tests/sensor_bus.rs):
  the healthy mark comes in its usual time. The program works for 31 ms at most without a
  rest, with the bus blocked as without.
- On one 4 Pro the climate sensor had stopped answering. It answered again after the update
  to this driver. Whether the steps above freed the bus or the restart through the loader
  did is not known. Nothing else here has been tried on a unit.
