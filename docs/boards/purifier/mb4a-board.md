# Mi Air Purifier 3C pin map (mb4a)

[3C product](../../products/purifier/mb4a.md) · [Board declaration](../../../mcu/boards/purifier/three_c.rs) · [Processor profiles](../../processors/README.md)

[Documentation](../../README.md) · [3C mb4](mb4-board.md) · [4 Lite rmb1](rmb1-board.md)

## Scope and evidence

The [board profile](../../../mcu/boards/purifier/three_c.rs) describes
the routes observed in MCU application `0012` for `zhimi.airp.mb4a` and
exercised with CortexSim's STM32F030C8 model. The observed application vector
base is `0x08002000`, and the simulated controller uses a nominal 48 MHz system
clock from HSI/2 and PLL ×12. The fitted MCU and package still require
inspection. The firmware version does not establish a PCB revision.

The candidate shares the same Standard-mode I²C2 timing and 20 Hz
segment refresh as mb4.
See the [clock tree](../../architecture/clock-tree.md#stm32f030).

## Routes

The [shared schematic](../../../mcu/boards/purifier/three_c.rs) declares routes for
the radio, particles, fan, filter contact, panel, buzzer, EEPROM and auxiliary
outputs. The `MB4A_BOARD` profile selects PB13 as its primary key. Key gestures differ from mb4.

| Function | Pin | Observed behaviour |
| --- | --- | --- |
| Power | PB13 | Active-low input for a separate power key |
| Mode and lock | PB14 | Active-low input. Hold for at least 5 s and release to toggle the lock. |

The [independent routing assertions](../../../mcu/boards/purifier-boards/tests/routes.rs)
check both key orders and the shared assignments. The
[CortexSim scenarios](../../../sim/cortexsim/firmware/segmented/README.md) exercise each profile
separately. The [mb4a radio profile](../../../mcu/products/purifier/mb4a/protocol.rs)
records this profile's identity, timing and country query.

The [key scanner](../../apps/purifier/controls.md#3c-and-4-lite) treats Power and Mode
separately. As on [mb4](mb4-board.md#eeprom-and-keys), child lock is
volatile and the controller starts off. Both profiles use the checked
minute counter at `0xe0` and the same 3,500 h filter scale. The
[storage scenarios](../../../sim/cortexsim/tests/segmented/storage.rs) run
against each packed application.

Physical qualification on mb4a still needs the same board, connector and
peripheral observations as mb4, plus confirmation of the key layout and
gestures. The stock application image supplies no loader, installation or
restore evidence. The candidate runs in simulation only.

## Particle UART evidence

Firmware 0012 produced no particle TX bytes in the H42, H43 and H44
transition probes. Successive PA8 edges were about 21 ms apart. This
differs from [0006](mb4-board.md#particle-uart-evidence). The [candidate](../../drivers/sensors/particles.md)
uses USART2 PA2 TX and PA3 RX at 9600 8N1. PA8 stays enabled.
Neither the connector wiring nor a recovery pulse is qualified.
