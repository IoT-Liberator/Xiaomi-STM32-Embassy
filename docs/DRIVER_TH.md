# Temperature and humidity sensors

The five [OLED profiles](PURIFIER_PROFILES.md) and the simulated
[4 Lite](PINMAP_RMB1.md) read two big-endian words from
I²C address `0x44`. Each word has its own CRC-8 (polynomial `0x31`, initial
value `0xFF`). The [shared decoder types](../mcu/crates/drivers/sensirion/src/lib.rs)
use tenths of a degree Celsius and tenths of a percent RH. A bad CRC rejects
the entire pair.

Neither 3C revision has a configured climate sensor. The
[4 Lite simulator](../sim/cortexsim/firmware/segmented/README.md) exercises
climate data and CRC recovery separately from the OLED MIIO paths below.

| Profile | Climate bus, SCL/SDA | Sensor protocol | Conversion wait | MIIO temperature / RH |
| --- | --- | --- | --- | --- |
| [3H](PINMAP_MB3.md) | I2C1 PB6/PB7 | SHT3x periodic | Separate start step | `3:8` / `3:7` |
| [Elite](PINMAP_MEB1.md) | I2C3 PA8/PC9 | SHT4x single shot | 20 ms | `3:7` / `3:1` |
| [4](PINMAP_MB5.md) | I2C1 PB6/PB7 | SHT4x single shot | 10 ms | `3:7` / `3:1` |
| [4 Pro](PINMAP_VB4.md) | I2C2 PB10/PB11 | SHT4x single shot | 10 ms | `3:7` / `3:1` |
| [Smartmi](PINMAP_ZA1.md) | I2C2 PB10/PB11 | SHT3x periodic | Fetch after startup | `3:8` / `3:7` |

These buses run at 100 kHz. The protocols identify compatible command sets.
Exact part markings of the last four are unverified. The 4 Pro's has given readings
on a unit.

## Conversion rules

Let `t` and `h` be the two unsigned raw words. Division below truncates toward
zero. SHT4x humidity is clamped to 0…1000 after conversion.

| Decoder | Temperature, 0.1 °C | Humidity, 0.1 %RH |
| --- | --- | --- |
| [SHT3x](../mcu/crates/drivers/sht3x/src/lib.rs) | `t * 1750 / 65535 - 450` | `h * 1000 / 65535` |
| [SHT4x](../mcu/crates/drivers/sht4x/src/lib.rs) Elite | `(((t * 21875) >> 13) - 45000) / 100` | `(((h * 15625) >> 13) - 6000) / 100` |
| SHT4x 4 and 4 Pro | `(t * 1750 - 450 * 65535) / 65535` | `(h * 125 / 65535 - 6) * 10` |

The SHT3x and the 4 family SHT4x decoders reject either raw word equal to
`0xFFFF`. Elite keeps CRC-valid full-scale readings. The [MIIO adapter](../mcu/crates/link-service/src/host_link/property_state.rs)
rounds RH to the nearest whole percent. MIIO temperature stays in Celsius
when the display selects Fahrenheit.

## Polling and recovery

One [climate task](../mcu/apps/purifier/src/sensors/climate.rs) runs on every OLED model. It asks
the [sensor](../mcu/crates/purifier-sensors/src/climate.rs) and waits a second.

- **3H and Smartmi:** the first step sends `21 26`. Each later step sends `E0 00` followed
  by a separate six-byte read, and holds the bus for the pair. A bus error or three
  successive rejected frames cause another start. The controller does not issue a break
  command before that.
- **Elite, 4 and 4 Pro:** a step sends `FD`, waits the interval above and reads six bytes.
  Other clients can use the bus during the wait.

A bus outage increments the 3H I²C error count once until a valid reading arrives.
The bus is [shared](../mcu/apps/purifier/src/runtime/shared_bus.rs) with the EEPROM and the tag reader on
3H, 4 and 4 Pro, with the touch controller on Elite and with the gas sensor on Smartmi.
The original v17 uses the same commands,
omits CRC validation and computes humidity in whole percent.

All five profiles retain the last valid pair for less than five seconds.
At expiry both values become unavailable and bit 3 of [`91:3`](MIIO_EXTENSIONS.md)
is set, including when no valid pair has arrived since boot. A fresh pair
clears the bit. Climate readings do not set fan demand.

## Smartmi gas compensation

Smartmi also uses I2C2 for the [gas sensor](../mcu/crates/product-inputs/src/gas.rs)
at `0x58`. Startup reads the serial number (`36 82`) and feature word (`20 2F`)
and starts measurement (`20 03`). Each poll sends `20 50`, waits 25 ms and
checks the CRC of each raw word. The ethanol channel feeds an adaptive
estimator. Its index is available as `3:1` in the range 0…500. This address
carries humidity on Elite, 4 and 4 Pro.

On every sixth valid gas frame, feature values 32…63 after masking with
`0xF1FF` allow an absolute-humidity command (`20 61`, two data bytes and CRC)
when the same poll produced valid climate data. A failed gas poll withdraws
the index immediately. The [gas sensor](../mcu/apps/purifier/src/sensors/gas.rs) is read by the climate task,
after the climate sensor. If startup or a measurement fails, it is identified again
a second later. After that succeeds, sampling resumes on the next poll. The [EEPROM layout](EEPROM_LAYOUT.md) reserves six
words for the Smartmi estimator.

## Verification

- [SHT3x tests](../mcu/crates/drivers/sht3x/tests/sensor.rs) and
  [SHT4x tests](../mcu/crates/drivers/sht4x/tests/frames.rs) cover conversions,
  CRC validation and transfer sequencing.
- [3H climate scenarios](../sim/cortexsim/tests/climate.rs) exercise signed
  temperatures, CRC rejection, expiry and restart. A silent sensor does not
  acknowledge, so they also exercise bus errors.
- [Polling scenarios](../sim/cortexsim/tests/sensor_bus/climate.rs) exercise
  CRC rejection, silence and recovery on the other four boards, including
  loss of periodic mode on Smartmi.
- The [Smartmi bus scenario](../sim/cortexsim/tests/sensor_bus.rs) starts
  with a silent gas sensor. It checks measurement and compensation when
  the sensor answers and resumed measurement after a sensor power cut.
- [Product scenarios](../sim/cortexsim/tests/link/start_and_link.rs) exercise both
  protocols and Smartmi compensation. [Gas vectors](../mcu/crates/product-inputs/tests/gas.rs)
  cover the estimator and its retained state.
