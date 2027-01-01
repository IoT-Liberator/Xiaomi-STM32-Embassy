# Smartmi Air Purifier pin map (za1)

[Smartmi product](../../products/purifier/za1.md) · [Board declaration](../../../mcu/boards/purifier/za1_board.rs) · [Physical routing](../../../mcu/boards/purifier/za1_board/routing.rs) · [Processor profiles](../../processors/README.md)

[Documentation](../../README.md) · [Board comparison](../../apps/purifier/README.md) · [3H](ac-m6-b01.md) · [Elite](meb1-board.md) · [4](mb5-board.md) · [4 Pro](ac-m15-sc-b01.md)

**`zhimi.airpurifier.za1` · stock MCU 0021 · application vectors `0x08002000`.**
The original configures **29 GPIOs**. The simulated GD32F30x board uses STM32F103RE
peripheral descriptions with a Cortex-M4F target. The precise MCU marking
and physical SRAM capacity remain unverified.

## Pin table

Direction is relative to the MCU. PP means push-pull and
OD means open-drain. SCL is readable for clock stretching. The GPIO mode
column describes the stock mux. EXTI lines, reserved functions and held
levels describe the [Rust binding](../../../mcu/boards/purifier/za1_board/pins.rs).
Reserved pins retain their mode with the peripheral idle.

The table uses STM32 peripheral names. The F1-style mux uses fixed AF
routes and floating UART RX inputs. AFIO_MAPR `0x02000000` keeps SWD on
PA13/PA14 and frees the JTAG pins, including PA15 and PB4. Output speed
is the 2 MHz GPIO setting unless marked otherwise. This setting describes
the pad driver, independently of the bus bit rate.

| Pin | Direction | GPIO mode | Signal | Role |
| --- | --- | --- | --- | --- |
| PA0 | In | Floating | `EXTI0` | Fan feedback (FG), falling edge |
| PA1 | Out | AF PP | `TIM2_CH2` | Fan clock, active high |
| PA2 | Out | AF PP | `USART2_TX` | MIIO to Wi-Fi module, 115200 baud |
| PA3 | In | Floating | `USART2_RX` | MIIO from Wi-Fi module |
| PA6 | Out | AF PP | `TIM3_CH1` | [Air-quality light](../../protocols/miio/properties.md#lights) |
| PA7 | Out | AF PP | `TIM3_CH2` | [Air-quality light](../../protocols/miio/properties.md#lights) |
| PA9 | Out | AF PP, 50 MHz | `USART1_TX` | Gesture module TX, 9600 baud |
| PA10 | In | Floating | `USART1_RX` | Gesture packets |
| PA15 | Out | GPIO PP | `GPIO` | Particle sensor control, high while the unit is on and 2 s longer, and for 2 s after the start |
| PB0 | Out | AF PP | `TIM3_CH3` | [Air-quality light](../../protocols/miio/properties.md#lights) |
| PB1 | Out | AF PP | `TIM3_CH4` | [Light behind the keys](../../protocols/miio/properties.md#lights) |
| PB4 | In | Floating | `EXTI4` | Filter door, high = open |
| PB6 | I/O | AF OD | `I2C1_SCL` | EEPROM and RFID clock |
| PB7 | I/O | AF OD | `I2C1_SDA` | EEPROM and RFID data |
| PB8 | Out | GPIO PP | `GPIO` | RFID reset, active high for the CLRC663 path |
| PB10 | I/O | AF OD | `I2C2_SCL` | Climate and gas sensor clock |
| PB11 | I/O | AF OD | `I2C2_SDA` | Climate and gas sensor data |
| PB12 | Out | GPIO PP | `GPIO` | OLED chip select, active low |
| PB13 | Out | AF PP | `SPI2_SCK` | OLED serial clock. Rust selects 10 MHz output mode |
| PB14 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data |
| PB15 | Out | AF PP | `SPI2_MOSI` | OLED commands and pixels. Rust selects 10 MHz output mode |
| PC2 | Out | GPIO PP | `GPIO` | Held high, load unknown |
| PC6 | Out | GPIO PP | `GPIO` | OLED reset, active low |
| PC7 | In | Floating | `EXTI7` | Power/mode key, active high |
| PC8 | Out | AF PP | `TIM8_CH3` | [Buzzer](../../drivers/inputs/buzzer.md#physical-outputs) |
| PC10 | Out | AF PP, 50 MHz | `UART4_TX` | Particle sensor TX, 9600 baud |
| PC11 | In | Floating | `UART4_RX` | Particle sensor frames |
| PC12 | Out | GPIO PP | `GPIO` | Held high, load unknown |
| PC15 | In | Floating | `GPIO` | Brightness key, active low, polled |

## Clocks, motor and contact

The [clock adapter](../../../mcu/boards/purifier-boards/src/clocks/mod.rs)
uses internal 8 MHz / 2 × 30 with the GD32 PLL extension. SYSCLK, APB2
and timer kernels run at 120 MHz, APB1 at 60 MHz. TIM5 uses PSC = 119
for the 1 MHz Embassy tick. The Standard-mode resolver derives FREQ / CCR / TRISE values of
60 / 300 / 60 for both I²C buses after the clock switch.

- PA1 is TIM2 channel 2 (GD32 TIMER1 channel 1). Stock uses `N = floor(125000 / floor(RPM / 4))`
  for positive requests. The timer actually counts at 120 MHz / 961.
  At 420 RPM, PSC = 960, ARR = 1189 and CCR2 = 594.
- PA0 feeds IRQ 6. The reported 900 RPM for 225 falling
  edges in one second implies 15 counted edges per revolution.
- Stock monitors both edges of PB4 and PC7. Rust uses the rising
  edge of each. PB4 high indicates an open filter door. The
  [interrupt handler](../../../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
  stops PWM and latches the opening. The supervisor also checks the level.
  The external bias on these floating inputs is unknown.

## Buses and panel

- USART2 carries MIIO. UART4 (GD32 UART3) carries
  [particle frames and commands](../../drivers/sensors/particles.md). Both stock and Rust
  drive PA15 on the sensor schedule. Its electrical effect on the sensor
  remains uncertain.
- The [panel service](../../apps/purifier/controls.md) handles five-byte gestures from
  USART1 separately from the PC7 and PC15 buttons. PC7 powers on, advances
  the mode or powers off on a hold. PC15 selects display brightness.
  The child lock is volatile. The [EEPROM map](../../../mcu/crates/purifier-storage/src/layout/za1.rs)
  keeps the gesture preference independently.
- I2C1 (GD32 I2C0) serves [EEPROM](../../drivers/storage/eeprom.md) at `0x50` and
  [RFID](../../drivers/storage/rfid.md) at `0x28`. PB8 resets the reader. I2C2 (GD32
  I2C1) serves a [periodic SHT3x-compatible sensor](../../drivers/sensors/climate.md) at
  `0x44` and an [SGP30-compatible gas sensor](../../../mcu/crates/product-inputs/src/gas.rs)
  at `0x58`. The [native TVOC channel](../../drivers/sensors/climate.md#optional-gas-measurements)
  depends on the feature word and IAQ startup response. Exact part and feature
  set remain unconfirmed. Both buses run at 100 kHz. Addresses are seven-bit.
- The [SSD1320-compatible panel](../../drivers/displays/oled.md) uses SPI2 mode 3 at
  7.5 MHz in this build. Byte columns 16–79 and rows 0–95 cover the 128 × 96 frame.
  The [physical routing](../../../mcu/boards/purifier/za1_board/routing.rs) selects DMA1
  channel 5 for display TX. USART1 gesture RX uses interrupts so the
  DMA channel is free. TIM3 drives the four lights at 1 kHz. The loads on
  PC2 and PC12 lack physical confirmation.

## Verification

The [register probe](../../../sim/cortexsim/examples/check_elf.rs) runs the
compiled Rust application through initialization, exercises the
[motor profile](../../../mcu/products/purifier/za1/motor.rs) and injects feedback
and contact interrupts. See [board checks](../../../mcu/boards/purifier-boards/PORTS.md)
for reproduction and [simulation tests](../../../sim/cortexsim/README.md)
for application behavior. These are simulator results. Physical wiring,
external bias, motor response and connector order require separate evidence.

## Particle UART evidence

The 0021 pin configuration enables UART4 TX and RX. The original did
not follow changes in the injected H43 readings during the observation
window. Rust applies the [common Cubic exchange](../../drivers/sensors/particles.md#h43-identity-and-calibration)
on PC10/PC11. PA15 follows its power schedule. The shared UART pinout
with Xiaomi 4 does not qualify a recovery pulse on this board.
