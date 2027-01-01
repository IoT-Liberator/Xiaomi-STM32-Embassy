# Temperature and humidity sensors

The five [OLED profiles](../../apps/purifier/README.md) and the simulated
[4 Lite](../../boards/purifier/rmb1-board.md) read two big-endian words from
I²C address `0x44`. Each word has its own CRC-8 (polynomial `0x31`, initial
value `0xFF`). The [shared decoder types](../../../mcu/crates/drivers/sensirion/src/lib.rs)
use tenths of a degree Celsius and tenths of a percent RH. A bad CRC rejects
the entire pair.

Neither 3C profile has a configured climate sensor. The
[4 Lite simulator](../../../sim/cortexsim/firmware/segmented/README.md) exercises
climate data and CRC recovery separately from the OLED MIIO paths below.

| Profile | Climate bus, SCL/SDA | Sensor protocol | Conversion wait | MIIO temperature / RH |
| --- | --- | --- | --- | --- |
| [3H](../../boards/purifier/ac-m6-b01.md) | I2C1 PB6/PB7 | SHT3x periodic | Separate start step | `3:8` / `3:7` |
| [Elite](../../boards/purifier/meb1-board.md) | I2C3 PA8/PC9 | SHT4x single shot | 20 ms | `3:7` / `3:1` |
| [4](../../boards/purifier/mb5-board.md) | I2C1 PB6/PB7 | SHT4x single shot | 10 ms | `3:7` / `3:1` |
| [4 Pro](../../boards/purifier/ac-m15-sc-b01.md) | I2C2 PB10/PB11 | SHT4x single shot | 10 ms | `3:7` / `3:1` |
| [Smartmi](../../boards/purifier/za1-board.md) | I2C2 PB10/PB11 | SHT3x periodic | Fetch after startup | `3:8` / `3:7` |
| [4 Lite](../../boards/purifier/rmb1-board.md) | I2C2 PF6/PF7 | SHT4x single shot | 10 ms | `3:7` / `3:1` |

These buses run at 100 kHz. The protocols identify compatible command sets.
A physical 4 Pro has supplied readings. Protocol compatibility alone
cannot establish the exact sensor marking.

## Acquisition and publication

The board selects the command, address and input contract. For example,
the [Elite attachment](../../../mcu/boards/purifier/meb1_board.rs) waits
20 ms and accepts CRC-valid full-scale words. The [4 Lite attachment](../../../mcu/boards/purifier/rmb1_board.rs)
waits 10 ms and rejects those words. These are retained transaction policies.
The exact parts and their minimum conversion times are unconfirmed.

The [build script](../../../mcu/apps/purifier/build.rs) selects the buffered
reader from `Board::climate_sensor()`. The [buffered reader](../../../mcu/apps/purifier/src/sensors/climate.rs)
and [polling reader](../../../mcu/apps/purifier/src/runtime/cooperative/climate.rs)
both use [Acquisition::decode](../../../mcu/crates/drivers/sht4x/src/lib.rs)
for SHT4x. It validates both CRCs and the full-scale rule, then returns
the same lossless pair of 16-bit words for every attachment that accepts
the frame. The [product](../../../mcu/products/purifier/meb1/mod.rs)
selects `sht4x_publication` separately. The [projection](../../../mcu/crates/drivers/sht4x/src/publication.rs)
works directly from those words. Changing precision leaves bus timing and
frame validity unchanged. The gas worker receives the validated sample in
tenths before product rounding, so changing the published humidity precision
leaves compensation unchanged.

## Conversion rules

Let `t` and `h` be the two unsigned raw words. Division below truncates toward
zero. SHT4x humidity is clamped to 0…1000 after conversion.

| Projection | Temperature, 0.1 °C | Humidity, 0.1 %RH |
| --- | --- | --- |
| [SHT3x](../../../mcu/crates/drivers/sht3x/src/lib.rs) | `t * 1750 / 65535 - 450` | `h * 1000 / 65535` |
| SHT4x `MilliUnits` on Elite | `(((t * 21875) >> 13) - 45000) / 100` | `(((h * 15625) >> 13) - 6000) / 100` |
| SHT4x `WholePercent` on 4, 4 Pro and 4 Lite | `(t * 1750 - 450 * 65535) / 65535` | `(h * 125 / 65535 - 6) * 10` |

The SHT3x and the 4 family SHT4x decoders reject either raw word equal to
`0xFFFF`. Elite keeps CRC-valid full-scale readings. The [OLED profiles](../../../mcu/crates/link-service/src/host_link/property_state.rs)
report tenths of a degree Celsius and round RH to the nearest whole percent.
The [4 Lite protocol](../../../mcu/products/purifier/numeric.rs) truncates
temperature toward zero to whole degrees Celsius and reports whole percent RH.
Selecting Fahrenheit on the display keeps radio temperatures in Celsius.

## Polling and recovery

One [climate task](../../../mcu/apps/purifier/src/sensors/climate.rs) runs on every OLED model.
Normally it waits one second after reading the [climate sensor](../../../mcu/crates/purifier-sensors/src/climate.rs).
When a gas sensor is active it schedules each cycle one second from the previous
start, so conversion waits do not accumulate in the gas baseline clock.

- **3H and Smartmi:** the first step sends `21 26`. Each later step sends `E0 00` followed
  by a separate six-byte read, and holds the bus for the pair. A bus error or three
  successive rejected frames cause another start. The controller does not issue a break
  command before that.
- **Elite, 4 and 4 Pro:** a step sends `FD`, waits the interval above and reads six bytes.
  Other clients can use the bus during the wait.

A bus outage increments the 3H I²C error count once until a valid reading arrives.
The bus is [shared](../../../mcu/apps/purifier/src/runtime/shared_bus.rs) with the EEPROM and the tag reader on
3H, 4 and 4 Pro, with the touch controller on Elite and with the gas sensor on Smartmi.
The original v17 uses the same commands,
omits CRC validation and computes humidity in whole percent.

All five OLED profiles retain the last valid pair for less than five seconds.
At expiry both values become unavailable and bit 3 of [`91:3`](../../protocols/service-91/README.md)
is set, including when no valid pair has arrived since boot. A fresh pair
clears the bit. Climate readings do not set fan demand.

The [4 Lite polling adapter](../../../mcu/apps/purifier/src/runtime/cooperative/climate.rs)
sends `FD`, waits 10 ms and reads six bytes. Its `3:7` and `3:1` fields
carry whole degrees Celsius and whole percent RH. A bad CRC, NACK or
transfer timeout clears both fields immediately, including the pair on
the [local source page](../../protocols/service-91/external-air.md#reads-and-errors). The next measurement starts one second
later. Bit 3 of `91:3` uses five seconds since the last valid sample or
boot. The [climate scenarios](../../../sim/cortexsim/tests/segmented/climate.rs)
exercise loss, recovery and display range. Both 3C profiles omit this fault.

## Optional gas measurements

The [gas worker](../../../mcu/apps/purifier/src/sensors/gas.rs) shares the climate task
and bus. Smartmi expects a gas sensor on I2C2 at `0x58`. Elite probes that address
once on I2C3 at startup. No populated gas device has been confirmed on Elite.
An unanswered probe leaves its normal climate and touch schedule in place.

Before starting measurements, the driver reads three serial words (`36 82`) and
the feature word (`20 2F`). Every word must pass its CRC. Smartmi retains the
original raw protocol check, versions 9…63 after masking with `0xF1FF`. Elite
also requires a zero high byte. Only then does the driver send `20 03`.
It drops the serial number. If both measurement paths fail, the next cycle
repeats identification. After a failed identification Smartmi continues
probing once per second and Elite leaves the port idle until reboot.

| Feature word | IAQ (`20 08`) | Raw signals (`20 50`) |
| --- | ---: | ---: |
| `0x0009` | 50 ms | 200 ms |
| `0x0020`…`0x0022` | 12 ms | 25 ms |
| Other accepted raw variants | no command | 25 ms |

The waits follow the [preliminary SGP30 command table](https://www.farnell.com/datasheets/2329395.pdf#page=10),
the [SVM30 module's SGP30 table](https://sensirion.com/en/media/documents/9152AD80/616538A9/Sensirion_Gas_Sensors_Datasheet_SVM30.pdf#page=11)
and the [SGP30 datasheet](https://sensirion.com/file/datasheet_sgp30#page=11).
Version `0x0021` uses the timings of its two neighbours. The bus is released
during each wait. Running IAQ followed by raw measurement is a firmware choice.
Confirm the installed feature word, command timing, startup responses and
baseline stability during interleaving on a physical sensor before relying
on gas accuracy. The native IAQ baseline starts afresh after initialization.

The two replies have identical framing. Each has two big-endian words with
separate CRCs. The [decoder](../../../mcu/crates/product-inputs/src/gas.rs) must see
the fixed IAQ response `400, 0` during the first 15 seconds. It withholds that
startup zero, then accepts a first word in 400…60000 and a TVOC concentration
in 0…60000 ppb. Only the second word is exposed. Zero is now a valid reading.
A failed command withdraws its own value, without invalidating the other
channel. Both channels expire after five seconds without a new sample.
If every startup reply is missing or corrupt, later plausible values cannot
authenticate the command. Native ppb stays unavailable until a new
initialization captures the signature. A healthy raw channel can continue
to provide an index meanwhile. A CRC failure after a confirmed startup
only invalidates that sample.

[Service 91](../../protocols/service-91/README.md) keeps the native reading (`91:16`) separate
from the [index-based estimate](../../../mcu/crates/external-air/src/gas.rs) (`91:17`).
The latter expresses equivalent fan demand on the ppb curve, has no calibrated
physical meaning and is available only with a fresh index and no native value.
An unpopulated port provides neither.

## Smartmi gas compensation

The raw ethanol word feeds a unitless adaptive index (0…500). Zero or a raw
value of 65000 or higher invalidates this input without refreshing the previous
index. On every sixth accepted raw frame, feature values 32…63 after masking
with `0xF1FF` allow an absolute-humidity command (`20 61`, two data bytes and
CRC) if the same cycle produced valid climate data.

Only Smartmi stores the six [EEPROM words](../../apps/purifier/eeprom-layout.md) of index history
and reports this index as `3:1`. On Elite, 4 and 4 Pro, `3:1` remains humidity.

## Verification

- [SHT3x tests](../../../mcu/crates/drivers/sht3x/tests/sensor.rs) and
  [SHT4x tests](../../../mcu/crates/drivers/sht4x/tests/frames.rs) cover conversions,
  CRC validation and transfer sequencing. [Attachment tests](../../../mcu/crates/product-inputs/tests/profiles.rs)
  substitute both output policies on each SHT4x board. For two raw words
  of 32768 both paths return 42.5 °C. Humidity is 56.5 or 56.0 %RH
  respectively before the final MIIO conversion.
- [3H climate scenarios](../../../sim/cortexsim/tests/climate.rs) exercise signed
  temperatures, CRC rejection, expiry and restart. A silent sensor does not
  acknowledge, so they also exercise bus errors.
- [Polling scenarios](../../../sim/cortexsim/tests/sensor_bus/climate.rs) exercise
  CRC rejection, silence and recovery on the other four boards, including
  loss of periodic mode on Smartmi.
- [Gas bus scenarios](../../../sim/cortexsim/tests/sensor_bus/gas.rs) cover startup,
  zero, CRC failure and index-only operation with synthetic sensors on Elite
  and Smartmi, plus recovery from a silent start on Smartmi.
- [Product scenarios](../../../sim/cortexsim/tests/link/start_and_link.rs) exercise both
  protocols and Smartmi compensation. [Gas vectors](../../../mcu/crates/product-inputs/tests/gas.rs)
  cover the estimator, its retained state and the native IAQ decoder.
