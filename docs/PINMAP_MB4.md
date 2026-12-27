# Xiaomi 3C pin map (mb4)

[Documentation](README.md) · [3C mb4a](PINMAP_MB4A.md) · [4 Lite rmb1](PINMAP_RMB1.md)

## Scope and evidence

The [board profile](../mcu/boards/purifier-boards/src/board/mb4.rs) describes the
routes observed in MCU application `0006` for `zhimi.airpurifier.mb4` and
exercised with CortexSim's STM32F030C8 model. The observed application vector
base is `0x08002000`. The simulated controller uses a nominal 48 MHz system
clock from HSI/2 and PLL ×12. The exact fitted MCU and package still require
inspection, and the application image leaves the loader region outside the
evidence.

## Routes

UART directions are relative to the MCU. Both links use 8N1. I²C addresses
are seven-bit values.

| Function | Pins | Observed configuration |
| --- | --- | --- |
| Radio | PB6 TX, PB7 RX | USART1 AF0, 115200 baud |
| Particle sensor | PA2 TX, PA3 RX | USART2 AF1, 9600 baud |
| Fan command | PB0 | TIM3 CH3, AF1 |
| Fan feedback | PA5 | Rising edges |
| Filter compartment contact | PB12 | High when open |
| Panel clock and data | PB8 clock, PB9 data | Two-wire link, MSB first |
| Local controls | PB14 power/mode, PB13 brightness | Active-low inputs, combined power and mode key |
| Buzzer | PA7 | TIM14 CH1, AF4 |
| EEPROM | PB10 SCL, PB11 SDA | I²C2 AF1, address `0x50`, 16-bit memory address |
| Particle sensor control candidate | PA8 | High during particle acquisition |
| Auxiliary output | PB2 | Held low, electrical role unresolved |

The profile has no observed climate sensor route. The
[independent routing assertions](../mcu/boards/purifier-boards/tests/routes.rs)
check the peripheral assignments, directions and pad collisions. The
[CortexSim scenarios](../sim/cortexsim/firmware/segmented/README.md) exercise the UART roles,
panel, fan, keys and contact. The [radio profile](../mcu/crates/profiles/src/segmented.rs)
records the identity and startup/reporting intervals separately from the pin map.

Physical qualification still needs the fitted MCU and package, board and
connector tracing, signal levels, sensor and panel parts, fan command and
feedback scaling, and stop timing. The passive profile describes an emulator
target. Loader entry, installation, backup and stock restore require separate
evidence.
