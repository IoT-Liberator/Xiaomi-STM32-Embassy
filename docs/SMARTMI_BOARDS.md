# Smartmi fan and humidifier boards

[Documentation](README.md) · [Fan board source](../mcu/boards/fan-boards/src/lib.rs) · [Humidifier board source](../mcu/boards/humidifier-boards/src/lib.rs) · [F0 simulation](../sim/f0/README.md)

The six stock MCU application images have vectors at `0x08002000` and
show a Cortex-M0 peripheral layout consistent with STM32F0 at a nominal
48 MHz. The bootloader is absent from the captures. The exact MCU, package,
connector order and compatibility across physical board revisions remain
unverified. CortexSim uses its STM32F030C8 model for the candidate probe.
The revision numbers below identify MCU applications.

[Fan controls](FAN.md) · [Humidifier controls](HUMIDIFIER.md) · [Physical panel evidence](SMARTMI_GALLERY.md#physical-panel-evidence)

## Products and reference revisions

| Model | Stock MCU versions | Radio dialect | Climate evidence | Display evidence |
| --- | --- | --- | --- | --- |
| `zhimi.humidifier.ca4` (Evaporative Humidifier 2) | `0017` | Numeric MIoT | SHT3x and HDC-family transactions | Three-wire serial |
| `zhimi.fan.za3` (Standing Fan 2) | `0013` | Legacy MiIO | EEPROM-only primary bus in the profile | Display bus unidentified |
| `zhimi.fan.za4` (Standing Fan 2S) | `0013`, `0014` | Legacy MiIO | EEPROM-only primary bus in the profile | Display bus unidentified |
| `zhimi.fan.za5` | `0018`, `0024` | Numeric MIoT | SHT3x transactions | Separate software I²C |

The [reference manifest](../sim/f0/comparison/pins.tsv) identifies each image
by model, region, version and hash. The [radio revision table](../mcu/crates/smartmi-link/src/identity.rs)
keeps announcements separate even where revisions share a pin map. ZA3 and
ZA4 0013 announce BLE version `1234` with product IDs 1059 and 1058
respectively. ZA4 0014 announces BLE version `0014`. Both ZA5 revisions use BLE product 2334 and
announce their respective versions.

## CA4 pin map

TX and RX are relative to the MCU. I²C addresses are seven-bit.

| Pins | Interface | Observation |
| --- | --- | --- |
| PA9 TX, PA10 RX | USART1 AF1, 115200 baud, 8N1 | Radio link |
| PA2 TX, PA3 RX | USART2 AF1, 9600 baud, 8N1, RX DMA | Accessory and message format unresolved |
| PB10 SCL, PB11 SDA | Software I²C | EEPROM `0x50`, SHT3x-compatible `0x44`, HDC-family-compatible `0x40` |
| PB8 SCL, PB9 SDA, PC13 EXTI | Auxiliary software I²C and interrupt | Traffic to `0x10`. Device identity and relation to water measurement remain unknown. |
| PA0 clock, PA1 data, PC14 strobe | Three-wire serial, LSB first | Display controller unidentified |
| PB12–PB15, PA8, PA11, PB5 | Stock output and pulse observations | PB12–PB15 are sequenced, PA8 toggles, PA11 pulses are counted and PB5 carries audible PWM. Electrical roles and safe levels require bench evidence. |

The [CA4 board notes](../mcu/boards/humidifier-boards/README.md) link the
stock USART observations to independent radio-side reports. The
[GPIO bus scenario](../sim/f0/scenarios/ca4_bus.rs) checks SDA and SCL
edges, address and command ACKs, dual CRCs and recovery with a simulated
SHT3x peer. HDC, the auxiliary bus and the display lack equivalent
candidate peripheral scenarios. [Application scenarios](../sim/f0/scenarios/ca4.rs)
supply water, speed and fault observations separately.

## Fan pin map

| Pins | Interface | ZA3 and ZA4 | ZA5 |
| --- | --- | --- | --- |
| PB6 TX, PB7 RX | USART1 AF0, 115200 baud, 8N1 | Radio with stock DMA | Radio with stock DMA |
| PB10 SCL, PB11 SDA | I²C2 AF1 | EEPROM `0x50` | EEPROM `0x50` and climate addresses `0x44`, `0x45` |
| Model-specific | Display bus | Unidentified | PA0 SCL, PA1 SDA, software I²C at `0x23` |
| PA5 | ADC1 channel 5 | External circuit unresolved | External circuit unresolved |
| PA9–PA12 | GPIO sequence | Stock oscillation sequence | Stock oscillation sequence |
| PB0, PA7 | Timer output mux | TIM3 CH3 AF1 and TIM14 CH1 AF4 | Same mux |
| PB8, PB9 | Timer output mux | TIM16 CH1 AF2 and TIM17 CH1 AF2 | Absent from the observed output map |
| PA3 | TIM15 CH2 AF0 | Input capture | Input capture |

Stock pinmux gives timer routes. It leaves the external drive assignments,
capture signal and conversion to physical units unresolved. The
[legacy reference experiments](../sim/f0/comparison/differences.md#sustained-fan-controls)
observed stopping without PA3 transitions and a separate restore sensitive to
PA4 stimuli. These observations establish behavior with those simulated
inputs. PA4 wiring, polarity and timing on a device remain open.
The [candidate capture scenario](../sim/f0/scenarios/capture.rs) checks
rising edges, timestamps, overcapture and recovery with a simulated 1 MHz
counter. It supplies no RPM conversion or output drive.
The [ZA5 climate scenario](../sim/f0/scenarios/climate.rs) uses an I²C2
peer with valid, busy and invalid responses.

## Simulation and device limits

The [UART runner](../sim/f0/scenarios/machine.rs) checks radio GPIO and
clock registers independently of the exchange. The [probe radio](../sim/f0/src/radio.rs)
polls the USART. Stock DMA and physical timing remain outside the test.
The [fan panel scenario](../sim/f0/scenarios/panel.rs) injects decoded
gestures through a mailbox, with a separate held-stop observation for
ZA3 and ZA4. The display buses above are stock observations. The mailbox
exercises panel policy without assigning button pins, decoding electrical
signals or driving a display.

[Decision scenarios](../sim/f0/scenarios/decision.rs) inject diagnosed
faults and observe requested state changes. [Restart scenarios](../sim/f0/scenarios/storage.rs)
use a synthetic journal and cover failed writes, corrupt records and
reconnection. Physical EEPROM layout and write behavior, raw ADC
thresholds, interlock inputs, output polarity and safe-off levels require
their own bench evidence.

The board crates provide metadata. The F0 probe has no actuator driver or
device image and uses a [synthetic reset handoff](../sim/f0/BOOT.md).
The [application limits for fan](../mcu/apps/fan/README.md) and
[humidifier](../mcu/apps/humidifier/README.md) apply to all six revisions.
MCU update remains disabled. The [simulator commands](../sim/f0/README.md)
run the candidate scenarios. The [reference comparison guide](../sim/f0/comparison/README.md)
explains the controlled OEM comparisons and their input requirements.
