# 3C and 4 Lite board observations

The [profiles](src/lib.rs) describe the application wiring exercised with
CortexSim's STM32F030C8 model. The exact fitted chip and package still need
inspection. The 48 MHz clock and the vector address describe the simulated
application. Pin assignments inferred from observed traffic need electrical
verification on each board revision.

| Signal | 3C mb4 | 3C mb4a | 4 Lite rmb1 |
| --- | --- | --- | --- |
| Radio, TX/RX at 115200 | USART1 PB6/PB7 | USART1 PB6/PB7 | USART2 PA2/PA3 |
| Particles, TX/RX at 9600 | USART2 PA2/PA3 | USART2 PA2/PA3 | USART1 PA9/PA10 |
| Clock / feedback | TIM3 CH3 PB0 / PA5 | TIM3 CH3 PB0 / PA5 | TIM14 CH1 PA4 / PA6 |
| Filter compartment | PB12 | PB12 | PB4 |
| Panel keys in order | PB14, PB13 | PB13, PB14 | PB14, PB15 |
| Digit clock, data, strobe | PB8, PB9 | PB8, PB9 | PB7, PB11, PB10 |
| EEPROM, address 0x50 | I2C2 PB10/PB11 | I2C2 PB10/PB11 | I2C1 PB8/PB9 |
| Ambient sensor, address 0x44 | None observed | None observed | I2C2 PF6/PF7 |

The two 3C variants differ in key placement and gestures. The model
holds PA8 high during particle acquisition and PB2 low. Their electrical
roles are inferred. On 4 Lite, PA11 high avoids the observed factory test.
A simulated I²C response proves protocol behaviour only. The peer selects
the bus and address independently of GPIO routing.

The [independent routing assertions](tests/routes.rs) check for pin
collisions and swapped UARTs. See [running the controllers](../../../sim/segmented/README.md).
