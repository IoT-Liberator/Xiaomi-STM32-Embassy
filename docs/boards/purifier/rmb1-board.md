# Xiaomi Smart Air Purifier 4 Lite pin map (rmb1)

[4 Lite product](../../products/purifier/rmb1.md) · [Board declaration](../../../mcu/boards/purifier/rmb1_board.rs) · [Processor profiles](../../processors/README.md)

[Documentation](../../README.md) · [3C mb4](mb4-board.md) · [3C mb4a](mb4a-board.md) · [Cooperative resource plan](../../architecture/resources.md#inspect-the-plan)

## Scope and evidence

The [board profile](../../../mcu/boards/purifier/rmb1_board.rs) describes
the routes observed in MCU application `0058` for `zhimi.airp.rmb1` and
exercised with CortexSim's STM32F030C8 model. The observed application vector
base is `0x08002000`, and the simulated controller uses a nominal 48 MHz system
clock from HSI/2 and PLL ×12. The fitted MCU and package still need inspection.

## Temperature display

In CortexSim, application 0058 displayed 22 at setting `14:1 = 1` and 71
at `14:1 = 2` for the same sample. The `3:7` response stayed at 22 °C.
The [renderer](../../../mcu/apps/purifier/src/segment_display.rs) converts the whole
Celsius value with integer truncation. It leaves values outside two digits
blank. In the same experiment the reference digits wrapped 100 to 00.
The temperature unit annunciator and the physical sign remain unconfirmed.

The candidate derives Standard-mode timing for I²C1 and I²C2, using
SYSCLK and APB1 respectively. The board declaration selects open-drain
pads with internal pull-ups on both controllers. The segment display samples state at 20 Hz.
See the [clock tree](../../architecture/clock-tree.md#stm32f030).

## Routes

UART directions are relative to the MCU. Both links use 8N1. I²C addresses
are seven-bit values.

| Function | Pins | Observed configuration |
| --- | --- | --- |
| Radio | PA2 TX, PA3 RX | USART2 AF1, 115200 baud |
| Particle sensor | PA9 TX, PA10 RX | USART1 AF1, 9600 baud |
| Fan command | PA4 | TIM14 CH1, AF4 |
| Fan feedback | PA6 | Rising edges |
| Filter compartment contact | PB4 | High when open |
| Panel clock, data and strobe | PB7 clock, PB11 data, PB10 strobe | Three-wire link, LSB first, active-low strobe |
| Local controls | PB14 power, PB15 mode | Active-low inputs. A Mode tap wakes a dark display. A 7 s hold unlocks the keys. |
| Buzzer | PB1 | TIM3 CH4, AF1 |
| EEPROM | PB8 SCL, PB9 SDA | I²C1 AF1, address `0x50`, 16-bit memory address |
| Climate sensor | PF6 SCL, PF7 SDA | I²C2 fixed-function route, address `0x44` |
| Startup input | PA11 | Driving it high in simulation avoided the observed factory test |

The simulated climate peer answers SHT4x commands. It responds on the
configured peripheral and address independently of GPIO routing. The sensor
part, the physical route to the sensor and the board-level role of PA11 still
need verification. The [independent routing assertions](../../../mcu/boards/purifier-boards/tests/routes.rs)
check the port assignments and separation of the EEPROM and climate buses.
The [CortexSim scenarios](../../../sim/cortexsim/firmware/segmented/README.md) exercise the UART roles,
panel, contact, fan and climate frame validation. The
[radio profile](../../../mcu/products/purifier/rmb1/protocol.rs) records startup and
report timing separately from the pin map.

Physical qualification also needs connector tracing, signal levels, fan
command and feedback scaling, and stop timing. This profile runs in simulation
only. Loader entry, installation, backup and stock restore
require separate evidence.

## Child lock and filter records

With synthetic settings in CortexSim, application 0058 wrote the lock
to `0x15` and started unlocked on the next boot. It also cleared `8:1`
while Mode was still held at 7.3 s, leaving power off and Auto selected.
The [Xiaomi FAQ, Product Usage Q4 and Q12](https://www.mi.com/global/support/faq/details/KA-691592/)
describes the 7 s unlock and clearing the lock on a power cycle.
The candidate [restores the lock](../../../mcu/crates/purifier-storage/src/sparse.rs)
with valid preferences. Only the radio can enable it. A [7 s Mode hold](../../apps/purifier/controls.md#3c-and-4-lite)
unlocks without starting the fan or changing mode. Release has no further
effect. The rear display button remains unmapped. Local reset combinations
remain unimplemented.

The [filter record](../../../mcu/crates/purifier-storage/src/sparse/filter.rs)
holds little-endian seconds at `0x0d–0x10`. With synthetic counters the
reference computes the remaining percentage from whole hours over
291 × 24 hours. `4:3` and `4:4` report whole days used and remaining.
The factory filter reset action `4:1` produced one contiguous four-byte write in
simulation. The physical EEPROM page size and behavior across `0x10`
still require qualification. The [candidate](../../../sim/cortexsim/tests/segmented/storage.rs)
splits a normal write at the page boundary and verifies the entire record.
A carry across that boundary uses an [intermediate invalid marker](../../drivers/storage/eeprom.md)
so that an interrupted checkpoint cannot look like a new filter on restart.

## Particle UART evidence

Application 0058 enabled USART1 TX and RX. Its simulated board lacked
an assigned particle control line, so the probe observed PA1, PA5, PA7 and
PB0 directly. PA1 stayed low. PA5, PA7 and PB0 went high about 1.2 ms
after startup and stayed high across Sleep, Auto, 65 s off, restart, 70 s
without measurements and subsequent recovery. A separate boot with no
stream did not identify a recovery output. PA7 remains unassigned.
The [candidate](../../drivers/sensors/particles.md) sends H43 Wake over the UART and waits
for passive recovery if Wake fails. It never switches an unknown supply.
