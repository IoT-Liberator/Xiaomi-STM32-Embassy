# Xiaomi 3C pin map (mb4)

[3C product](../../products/purifier/mb4.md) · [Board declaration](../../../mcu/boards/purifier/mb4_board.rs) · [Processor profiles](../../processors/README.md)

[Documentation](../../README.md) · [3C mb4a](mb4a-board.md) · [4 Lite rmb1](rmb1-board.md)

## Scope and evidence

The [board profile](../../../mcu/boards/purifier/three_c.rs) describes the
routes observed in MCU application `0006` for `zhimi.airpurifier.mb4` and
exercised with CortexSim's STM32F030C8 model. The observed application vector
base is `0x08002000`. The simulated controller uses a nominal 48 MHz system
clock from HSI/2 and PLL ×12. The exact fitted MCU and package still require
inspection, and the application image leaves the loader region outside the
evidence.

The candidate derives Standard-mode timing for I²C2 and samples the
segment display state at 20 Hz. The GPIO bit edges are instruction paced.
See the [clock tree](../../architecture/clock-tree.md#stm32f030).

## Routes

The [shared schematic](../../../mcu/boards/purifier/three_c.rs) declares
the physical buses used by both revisions. The
[mb4 declaration](../../../mcu/boards/purifier/mb4_board.rs) selects its
key order. The panel link is driven by GPIO.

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
| EEPROM | PB10 SCL, PB11 SDA | I²C2 AF1, open drain with internal pull-ups in the candidate, address `0x50`, 16-bit memory address |
| Particle sensor control candidate | PA8 | High during particle acquisition |
| Auxiliary output | PB2 | Held low, electrical role unresolved |

The profile has no observed climate sensor route. The
[independent routing assertions](../../../mcu/boards/purifier-boards/tests/routes.rs)
check the peripheral assignments, directions and pad collisions. The
[CortexSim scenarios](../../../sim/cortexsim/firmware/segmented/README.md) exercise the UART roles,
panel, fan, keys and contact. The [radio profile](../../../mcu/products/purifier/mb4/protocol.rs)
records the identity and startup/reporting intervals separately from the pin map.

Physical qualification still needs the fitted MCU and package, board and
connector tracing, signal levels, sensor and panel parts, fan command and
feedback scaling, and stop timing. The packed application runs in simulation.
Loader entry, installation, backup and stock restore require separate
evidence.

## EEPROM and keys

The [3C records](../../../mcu/crates/purifier-storage/src/sparse.rs) store
buzzer, brightness, mode and Favorite RPM with a CRC per field. Child lock
is volatile. The application starts off and leaves the original power
record alone. It does not initialize an erased EEPROM. The original
application may start powered on if its saved request remains set.

The [filter record](../../../mcu/crates/purifier-storage/src/sparse/filter.rs)
at `0xe0` contains four little-endian bytes of minutes followed by the
little-endian CRC-16/XMODEM of those bytes. With synthetic records in
simulation, `4:3` reports whole hours and `4:1` rounds the percentage
remaining over 3,500 h to the nearest integer. The [candidate](../../../mcu/apps/purifier/src/filter/numeric_usage.rs)
keeps wear in RAM when the CRC fails. The combined [Power/Mode key](../../apps/purifier/controls.md#3c-and-4-lite)
differs from the separate keys on mb4a.

## Particle UART evidence

With simulated H42, H43 and H44 inputs, application 0006 prepared
valid E4 packets for both 42 4D and 43 4D at different points. It prepared
Sleep before lowering PA8 and Wake after raising it. In the simulated DMA
transfer the first packet stopped after two bytes. The stack source of
later transfers changed within 3–6 µs, before the next character time of
about 1.04 ms. Both header checks found zero complete E4 commands on TX.
The initial 16 bytes comprised 2 + 7 + 7, with seven more at Off and at On.
An independent per-transfer reconstruction matched all 30 emitted bytes
and the uninstrumented run. This result depends on the simulated DMA timing.
No physical defect has been established. The [candidate](../../drivers/sensors/particles.md)
keeps each command in static storage until the polled transmission ends.
PA8 remains enabled. It is not a qualified SET or RESET line.
