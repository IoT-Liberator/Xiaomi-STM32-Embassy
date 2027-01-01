# Smartmi fan and humidifier boards

[Products](../products/README.md) · [Fan pin maps](fan/README.md) · [Humidifier pin map](humidifier/ca4.md) · [Fan board source](../../mcu/boards/fan/lib.rs) · [Humidifier board source](../../mcu/boards/humidifier/lib.rs) · [CortexSim simulation](../../sim/cortexsim/firmware/fan_humidifier/README.md)

The six stock MCU application images have vectors at `0x08002000` and
show a Cortex-M0 peripheral layout consistent with STM32F0 at a nominal
48 MHz. The bootloader is absent from the captures. The exact MCU, package,
connector order and compatibility across physical board revisions remain
unverified. CortexSim uses its STM32F030C8 model for the candidate probe.
The revision numbers below identify MCU applications.

[Fan controls](../apps/fan/README.md) · [Humidifier controls](../apps/humidifier/README.md) · [Control panels](#control-panels)

## Products and reference revisions

| Model | Stock MCU versions | Radio dialect | Climate evidence | Display evidence |
| --- | --- | --- | --- | --- |
| `zhimi.humidifier.ca4` (Evaporative Humidifier 2) | `0017` | Numeric MIoT | SHT3x and HDC-family transactions | Three-wire serial |
| `zhimi.fan.za3` (Standing Fan 2) | `0013` | Legacy MiIO | EEPROM-only primary bus in the profile | Display bus unidentified |
| `zhimi.fan.za4` (Standing Fan 2S) | `0013`, `0014` | Legacy MiIO | EEPROM-only primary bus in the profile | Display bus unidentified |
| `zhimi.fan.za5` (Standing Fan 3) | `0018`, `0024` | Numeric MIoT | SHT3x transactions | Separate software I²C |

The [reference manifest](../../sim/comparison/smartmi/pins.tsv) identifies each image
by model, region, version and hash. Each [product declaration](../products/README.md)
keeps radio announcements separate even where revisions share a pin map. ZA3 and
ZA4 0013 announce BLE version `1234` with product IDs 1059 and 1058
respectively. ZA4 0014 announces BLE version `0014`. Both ZA5 revisions use BLE product 2334 and
announce their respective versions.

## Control panels

The available evidence identifies fixed indicators on the fans and a
numeric readout on the humidifier. None of the four profiles has a
confirmed OLED controller or a decoded graphics frame. The
[OLED gallery](../gallery/walkthrough/README.md) covers the five air purifiers with known
display controllers.

| Model | What the user can see | Evidence |
| --- | --- | --- |
| [ZA3 · Standing Fan 2](https://home.miot-spec.com/p/zhimi.fan.za3) | Four LEDs show the speed setting. A fifth shows Wi-Fi status. | [Hands-on inspection](https://www.china-gadgets.de/xiaomi-smartmi-standing-fan-2-test/) |
| [ZA4 · Standing Fan 2S](https://home.miot-spec.com/p/zhimi.fan.za4) | Separate speed and Wi-Fi indicators. | [Smartmi manual, pages 1–2](https://cdn.shopify.com/s/files/1/0559/3933/4280/files/Standing_Fan_2s-User_Manual.pdf?v=1643270765) · [LED display specification](https://us.smartmiglobal.com/products/standing-fan-2s) |
| [ZA5 · Standing Fan 3](https://home.miot-spec.com/p/zhimi.fan.za5) | Four speed LEDs flash together during remote pairing. A separate light indicates battery status. | [Smartmi manual, pages 8–9](https://cdn.shopify.com/s/files/1/0559/3933/4280/files/Standing_Fan_3-User_Manual.pdf?v=1643270765#page=8) · [LED display specification](https://eu.smartmiglobal.com/products/standing-fan-3) |
| [CA4 · Evaporative Humidifier 2](https://home.miot-spec.com/p/zhimi.humidifier.ca4) | The readout shows relative humidity during normal operation and water percentage while filling. Indicators show water level, mode and Wi-Fi status. | [Smartmi manual, page 6](https://cdn.shopify.com/s/files/1/0559/3933/4280/files/Evaporative_Humidifier_2-User_Manual.pdf?v=1643270764#page=6) · [Model identification](https://community.home-assistant.io/t/xiaomi-humidifier-support/35672/157) |

These descriptions apply to the documented products. They do not establish
the panel part number on each board revision. The CA4 manual leaves the
display technology unspecified. Its water percentage also needs a verified
conversion from the [raw radio value](../apps/humidifier/README.md#water-climate-and-the-control-decision).

The [reference versions](../../sim/comparison/smartmi/pins.tsv) also give evidence
about the kind of data sent to the panel. In the CA4 0017 application,
the display routine assembles 14 bytes of segment and indicator data,
with separate enable and brightness commands. ZA5 addresses 18 individual
channels on its display bus. These observations come from the original
applications. They support a fixed indicator layout. They do not identify
the panel components or map each bit or channel to a visible element.

The [fan panel tests](../../sim/cortexsim/tests/fan_humidifier/panel.rs) exercise input handling
only.

## Simulation and device limits

The [UART runner](../../sim/cortexsim/tests/fan_humidifier/machine.rs) checks radio GPIO and
clock registers independently of the exchange. The [probe radio](../../sim/cortexsim/firmware/fan_humidifier/src/radio.rs)
polls the USART. Stock DMA and physical timing remain outside the test.
The [fan panel scenario](../../sim/cortexsim/tests/fan_humidifier/panel.rs) injects decoded
gestures through a mailbox, with a separate held-stop observation for
ZA3 and ZA4. The display buses in the pin maps are stock observations. The mailbox
exercises panel policy without assigning button pins, decoding electrical
signals or driving a display.

[Decision scenarios](../../sim/cortexsim/tests/fan_humidifier/decision.rs) inject diagnosed
faults and observe requested state changes. [Restart scenarios](../../sim/cortexsim/tests/fan_humidifier/storage.rs)
use a synthetic journal and cover failed writes, corrupt records and
reconnection. Physical EEPROM layout and write behavior, raw ADC
thresholds, interlock inputs, output polarity and safe-off levels require
their own bench evidence.

The board crates provide metadata. The CortexSim probe has no actuator driver or
device image and uses a [synthetic reset handoff](../../sim/cortexsim/firmware/fan_humidifier/BOOT.md).
The [application limits for fan](../../mcu/apps/fan/README.md) and
[humidifier](../../mcu/apps/humidifier/README.md) apply to all six revisions.
MCU update remains disabled. The [simulator commands](../../sim/cortexsim/firmware/fan_humidifier/README.md)
run the candidate scenarios. The [reference comparison guide](../../sim/comparison/smartmi/README.md)
explains the controlled OEM comparisons and their input requirements.
