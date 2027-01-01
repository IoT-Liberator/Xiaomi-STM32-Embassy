# Xiaomi Smart Air Purifier 4 Pro pin map (vb4)

[4 Pro product](../../products/purifier/vb4.md) · [Board declaration](../../../mcu/boards/purifier/ac_m15_sc_b01.rs) · [Physical routing](../../../mcu/boards/purifier/ac_m15_sc_b01/routing.rs) · [Processor profiles](../../processors/README.md)

[Documentation](../../README.md) · [Board comparison](../../apps/purifier/README.md) · [3H](ac-m6-b01.md) · [Elite](meb1-board.md) · [4](mb5-board.md) · [Smartmi](za1-board.md)

**`zhimi.airp.vb4` · stock MCU 0027 · application vectors `0x08008000`.**
The original configures **32 GPIOs**. U2 on the
[photographed AC-M15-SC_B01 rev 1.5 board](https://github.com/dhewg/esphome-miot/wiki/Xiaomi-Smart-Air-Purifier-4-Pro)
is marked GD32F303RCT6. The marking identifies that example. The
simulator uses STM32F103RC peripheral descriptions and a Cortex-M4F target.

## Pin table

Direction is relative to the MCU. PP means push-pull and
OD means open-drain. SCL is readable for clock stretching. The GPIO mode
column describes the stock mux. EXTI lines, reserved functions and held
levels describe the [Rust binding](../../../mcu/boards/purifier/ac_m15_sc_b01/pins.rs).
Reserved pins retain their mode with the peripheral idle.

The table uses STM32 peripheral names. The F1-style mux uses fixed AF
routes and floating UART RX inputs. AFIO_MAPR `0x02000000` keeps SWD on
PA13/PA14 and frees the JTAG pins, including PA15 and PB4. Output speed
is the 2 MHz GPIO setting unless marked otherwise. This setting describes
the pad driver, independently of the bus bit rate.

| Pin | Direction | GPIO mode | Signal | Role |
| --- | --- | --- | --- | --- |
| PA1 | Out | GPIO PP | `GPIO` | Particle sensor control, driven low during scheduled sleep |
| PA2 | Out | AF PP | `USART2_TX` | Particle sensor TX, 9600 baud |
| PA3 | In | Floating | `USART2_RX` | Particle sensor frames |
| PA5 | In | Pull-up | `EXTI5` | Upper lid, high = open |
| PA9 | Out | AF PP | `TIM1_CH2` | Air-quality indicator, reserved |
| PA10 | Out | AF PP | `TIM1_CH3` | Air-quality indicator, probably green |
| PA11 | Out | AF PP | `TIM1_CH4` | Air-quality indicator, probably red |
| PA15 | Out | GPIO PP | `GPIO` | Held high, load unknown |
| PB0 | In | Pull-up | `GPIO` | Key 2, display brightness, active low, polled |
| PB2 | Out | GPIO PP | `GPIO` | RFID reset, active high for the CLRC663 path |
| PB4 | Out | GPIO PP | `GPIO` | Motor auxiliary output, held high |
| PB5 | Out | GPIO PP | `GPIO` | Motor auxiliary output, low after the lid switched the unit off |
| PB6 | In | Pull-up | `GPIO` | Key 1, mode, active low, polled |
| PB7 | In | Pull-up | `EXTI7` | Key 0, power, active low |
| PB8 | Out | AF PP | `TIM4_CH3` | Fan clock, active high |
| PB9 | In | Floating | `EXTI9` | Fan feedback (FG), falling edge |
| PB10 | I/O | AF OD | `I2C2_SCL` | Climate sensor, EEPROM and RFID clock |
| PB11 | I/O | AF OD | `I2C2_SDA` | Climate sensor, EEPROM and RFID data |
| PB12 | Out | GPIO PP | `GPIO` | OLED chip select, active low |
| PB13 | Out | AF PP | `SPI2_SCK` | OLED serial clock. Rust selects 10 MHz output mode |
| PB14 | Out | GPIO PP | `GPIO` | Tone sequence auxiliary output, high from the first tone on |
| PB15 | Out | AF PP | `SPI2_MOSI` | OLED commands and pixels. Rust selects 10 MHz output mode |
| PC4 | In | Pull-up | `EXTI4` | Filter door, high = open |
| PC6 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data |
| PC7 | Out | GPIO PP | `GPIO` | OLED reset, active low |
| PC8 | Out | GPIO PP | `GPIO` | Held high from the first instructions on. Most likely the supply of the Wi-Fi module |
| PC9 | Out | AF PP | `TIM8_CH4` | Buzzer |
| PC10 | Out | AF PP | `UART4_TX` | MIIO to Wi-Fi module, 115200 baud |
| PC11 | In | Floating | `UART4_RX` | MIIO from Wi-Fi module |
| PC12 | Out | AF PP | `UART5_TX` | Diagnostic TX, reserved |
| PC13 | Out | GPIO PP | `GPIO` | [Ionizer](../../protocols/miio/properties.md#ionizer-plasma-and-uv), high = on |
| PD2 | In | Floating | `UART5_RX` | Diagnostic RX, reserved |

## Clocks, motor and contacts

The [clock adapter](../../../mcu/boards/purifier-boards/src/clocks/mod.rs)
uses internal 8 MHz / 2 × 18 with the GD32 PLL extension. SYSCLK, APB2
and timer kernels run at 72 MHz, APB1 at 36 MHz. TIM5 supplies the 1 MHz
Embassy tick. Peripheral divisors use the final clock rates.

- PB8 is TIM4 channel 3 (GD32 TIMER3 channel 2). Stock uses `N = floor(125000 / floor(RPM / 4))` for positive
  requests. The timer actually counts at 72 MHz / 577. At 490 RPM,
  PSC = 576, ARR = 1023 and CCR3 = 511 produce about 121.86 Hz.
  To recover, stock raises PB5 then PB4.
  The electrical action of these auxiliary signals remains uncertain.
- PB9 counts falling edges (IRQ 23). A simulated
  225 edges in one second yields 900 RPM, implying 15 counted edges per
  revolution. In Rust, [EXTI9_5](../../../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
  handles PB9, PB7 and PA5 from a single pending snapshot.
- PC4 and PA5 high indicate an open filter door and upper lid respectively.
  The Rust handlers stop PWM and latch
  the opening on either rising edge. The supervisor also checks both levels.
- The [simulated TIM3 deadline](../../../mcu/boards/purifier-boards/src/drivers/deadline.rs)
  starts with the motor executor. TIM3 gates TIM4 after 20 ms without a feed,
  even with interrupts masked. See [the timer routes](../../apps/purifier/motor-deadlines.md).

## Buses and panel

- UART4 (GD32 UART3) carries MIIO. USART2 receives
  [particle frames](../../drivers/sensors/particles.md). Stock uses DMA1 channel 6 for RX
  and raises PA1. Rust buffers the UART by interrupt and
  drives PA1 with the sensor's schedule. The stock UART5 console runs at 115200 baud.
- I2C2 (GD32 I2C1) runs at 100 kHz on PB10/PB11. Its seven-bit addresses
  are `0x50` for [EEPROM](../../drivers/storage/eeprom.md), `0x28` for
  [RFID](../../drivers/storage/rfid.md) and `0x44` for the [SHT4x-compatible sensor](../../drivers/sensors/climate.md).
  Stock resets the reader with PB2.
- The [SSD1327-compatible panel](../../drivers/displays/oled.md) uses SPI2 mode 0 at
  4.5 MHz. Stock and the [Rust driver](../../../mcu/boards/purifier-boards/src/drivers/oled.rs)
  use DMA1 channel 5 for TX. D/C is
  PC6, reset is PC7 and PB14 belongs to the tone sequence. TIM1 indicator
  channel colors remain uncertain.
- The [key handler](../../apps/purifier/controls.md) maps PB7, PB6 and PB0 to IDs 0, 1
  and 2. Rust latches the falling edge of PB7 and polls the others.
  PC13 is the ionizer.

## Verification

The [register probe](../../../sim/cortexsim/examples/check_elf.rs) runs the
compiled Rust application through initialization, exercises the
[motor profile](../../../mcu/products/purifier/vb4/motor.rs) and injects feedback
and contact interrupts. See [board checks](../../../mcu/boards/purifier-boards/PORTS.md)
for reproduction and [simulation tests](../../../sim/cortexsim/README.md)
for application behavior. On [one unit](../../validation/units.md) sensors, display, keys, fan and filter
reader worked with these assignments. External bias and connector order
require separate evidence.

## Particle UART evidence

The 0027 pin configuration enables both directions. The [Cubic driver](../../drivers/sensors/particles.md#recovery-and-sleep)
tries Wake on USART2 first. If the stream stays silent, the existing
1.1 s low pulse on PA1 is available. The 3H and 4 Pro sensor swap provided
evidence of reception only. It did not establish recovery on a physical 4 Pro.
