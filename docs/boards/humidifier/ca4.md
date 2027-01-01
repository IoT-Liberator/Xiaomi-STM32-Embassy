# Evaporative Humidifier 2 pin map

[Product](../../products/humidifier/ca4.md) · [Board declaration](../../../mcu/boards/humidifier/ca4.rs) · [Panel evidence](../smartmi.md#control-panels) · [Simulation limits](../smartmi.md#simulation-and-device-limits)

The provisional `ca4` map describes the observed routes on MCU version
`0017`. The fitted MCU and PCB markings remain unknown.

TX and RX are relative to the MCU. I²C addresses are seven-bit.

| Pins | Interface | Observation |
| --- | --- | --- |
| PA9 TX, PA10 RX | USART1 AF1, 115200 baud, 8N1 | Radio link |
| PA2 TX, PA3 RX | USART2 AF1, 9600 baud, 8N1, RX DMA | Accessory and message format unresolved |
| PB10 SCL, PB11 SDA | Software I²C | EEPROM `0x50`, SHT3x-compatible `0x44`, HDC-family-compatible `0x40` |
| PB8 SCL, PB9 SDA, PC13 EXTI | Auxiliary software I²C and interrupt | Traffic to `0x10`. Device identity and relation to water measurement remain unknown. |
| PA0 clock, PA1 data, PC14 strobe | Three-wire serial, LSB first | Display controller unidentified |
| PB12–PB15, PA8, PA11, PB5 | Stock output and pulse observations | PB12–PB15 are sequenced, PA8 toggles, PA11 pulses are counted and PB5 carries audible PWM. Electrical roles and safe levels require bench evidence. |

The [CA4 board notes](../../../mcu/boards/humidifier/README.md) link the
stock USART observations to independent radio-side reports. The
[GPIO bus scenario](../../../sim/cortexsim/tests/fan_humidifier/ca4_bus.rs) checks SDA and SCL
edges, address and command ACKs, dual CRCs and recovery with a simulated
SHT3x peer. The [probe driver](../../../sim/cortexsim/firmware/fan_humidifier/src/ca4_bus.rs)
derives its half-period from the 48 MHz board plan and a synthetic
100 kHz ceiling. Physical timing remains unverified. HDC, the auxiliary bus and the display lack equivalent
candidate peripheral scenarios. [Application scenarios](../../../sim/cortexsim/tests/fan_humidifier/ca4.rs)
supply water, speed and fault observations separately.
