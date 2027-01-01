# Xiaomi Smart Air Purifier Elite pin map (meb1)

[Elite product](../../products/purifier/meb1.md) · [Board declaration](../../../mcu/boards/purifier/meb1_board.rs) · [Pin assignments](../../../mcu/boards/purifier/meb1_board/pins.rs) · [Processor profiles](../../processors/README.md)

[Documentation](../../README.md) · [Board comparison](../../apps/purifier/README.md) · [3H](ac-m6-b01.md) · [4](mb5-board.md) · [4 Pro](ac-m15-sc-b01.md) · [Smartmi](za1-board.md)

**`zhimi.airp.meb1` · stock MCU 0057 · application vectors `0x08008000`.**
The original configures 36 GPIOs. All 19 alternate functions match the
STM32F412RE HAL. The package marking remains unverified.

PB3 and PC11 drive the UV lamp and the plasma stage. They are high only
[while the fan runs behind a closed door](../../protocols/miio/properties.md#ionizer-plasma-and-uv).

## Pin table

Direction is relative to the MCU. PP means push-pull and
OD means open-drain. SCL is readable for clock stretching. The GPIO mode
column describes the stock mux. EXTI lines, reserved functions and held
levels describe the [Rust binding](../../../mcu/boards/purifier/meb1_board/pins.rs).
Reserved pins retain their mode with the peripheral idle.

AF numbers use the STM32F4 convention. The default here is low output
speed with no internal pull. PA13 and PA14 retain their debug functions.

| Pin | Direction | GPIO mode | Signal | Role |
| --- | --- | --- | --- | --- |
| PA0 | Out | GPIO PP | `GPIO` | Particle sensor control, high while the unit is on |
| PA1 | Out | GPIO PP | `GPIO` | Strikes the chime, 6 ms high for each note |
| PA2 | Out | AF7 PP, very high | `USART2_TX` | Particle sensor TX mux, stock TE clear, Rust TE set |
| PA3 | In | AF7 PP, very high | `USART2_RX` | Particle sensor frames, 9600 baud |
| PA5 | In | Input, pull-up | `EXTI5` | Open contact, high = stop. Both edges in stock, rising in Rust |
| PA7 | Out | AF9 PP | `TIM14_CH1` | Pitch of the [chime](../../drivers/inputs/buzzer.md#elite-4-4-pro-and-smartmi) |
| PA8 | I/O | AF4 OD, pull-up | `I2C3_SCL` | Climate sensor and touch clock |
| PA9 | Out | AF1 PP | `TIM1_CH2` | [Air-quality light](../../protocols/miio/properties.md#lights) |
| PA10 | In | Input | `EXTI10` | Touch interrupt, falling edge |
| PA11 | Out | AF8 PP, very high | `USART6_TX` | Diagnostic TX, reserved |
| PA12 | In | AF8 PP, very high | `USART6_RX` | Diagnostic RX, reserved |
| PA15 | Out | AF1 PP | `TIM2_CH1` | [Light behind the keys](../../protocols/miio/properties.md#lights) |
| PB1 | Out | GPIO PP | `GPIO` | Probable touch reset, held high |
| PB3 | Out | GPIO PP, pull-down | `GPIO` | UV lamp, high = on |
| PB4 | In | Input | `EXTI4` | Fan feedback (FG), falling edge |
| PB5 | Out | AF2 PP | `TIM3_CH2` | Fan clock, active low |
| PB6 | Out | AF7 PP, very high | `USART1_TX` | MIIO to Wi-Fi module, 115200 baud |
| PB7 | In | AF7 PP, very high | `USART1_RX` | MIIO from Wi-Fi module |
| PB8 | I/O | AF4 OD, pull-up | `I2C1_SCL` | EEPROM and RFID clock |
| PB9 | I/O | AF4 OD, pull-up | `I2C1_SDA` | EEPROM and RFID data |
| PB10 | Out | AF1 PP | `TIM2_CH3` | [Light behind the keys](../../protocols/miio/properties.md#lights) |
| PB12 | Out | GPIO PP, pull-up | `GPIO` | OLED chip select, active low |
| PB13 | Out | AF5 PP | `SPI2_SCK` | OLED serial clock. Rust selects high slew |
| PB14 | Out | GPIO PP | `GPIO` | OLED reset, active low |
| PB15 | Out | AF5 PP | `SPI2_MOSI` | OLED commands and pixels. Rust selects high slew |
| PC0 | Out | GPIO PP | `GPIO` | Release of the motor, low from an open door until the motor runs again |
| PC6 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data |
| PC7 | Out | AF3 PP | `TIM8_CH2` | [Air-quality light](../../protocols/miio/properties.md#lights) |
| PC8 | Out | AF3 PP | `TIM8_CH3` | [Air-quality light](../../protocols/miio/properties.md#lights) |
| PC9 | I/O | AF4 OD, pull-up | `I2C3_SDA` | Climate sensor and touch data |
| PC10 | Out | GPIO PP | `GPIO` | Held high, load unknown |
| PC11 | Out | GPIO PP | `GPIO` | Plasma stage, high = on |
| PC12 | Out | GPIO PP | `GPIO` | RFID reset, reader-dependent polarity |
| PC13 | Out | GPIO PP | `GPIO` | Held high, load unknown |
| PC14 | Out | GPIO PP, pull-up | `GPIO` | Follows a stored option in stock, held high, load unknown |
| PD2 | Out | GPIO PP | `GPIO` | Supply of the motor, high 300 ms before the clock starts, low after it stops |

## Clocks and motor

The [clock setup](../../../mcu/boards/purifier-boards/src/clocks/mod.rs) uses
HSI16 with PLL M = 16, N = 144 and P = 2. SYSCLK, APB2 and timer kernels
run at 72 MHz, APB1 at 36 MHz. TIM5 supplies 1 MHz Embassy time. TIM2
belongs to the backlight pin pair.

- PB5 is the active-low TIM3 channel 2 output.
  Stock preserves half-hertz targets. For a
  positive request, `N = floor(4000000 / RPM)`. At 470 RPM, PSC = 71,
  ARR = 8509 and CCR2 = 4255, giving about 117.51 Hz.
- PB4 counts falling edges on IRQ 10. The stock pulse count
  and a TIM7 window of 100 × 10 ms give a scale of four RPM per edge/s,
  equivalent to 15 counted edges per revolution.
- PA5 high clears the running state and lowers PC0.
  The stock motor sequence also uses PD2.
  The identity of the protected cover and the electrical action of PC0
  and PD2 are uncertain. The [Rust interrupt](../../../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
  disables the PWM on opening and latches the event for the supervisor.

## Buses and panel

- USART1 carries MIIO. USART2 receives [particle frames](../../drivers/sensors/particles.md)
  on PA3. Firmware 0057 maps PA2 but leaves TE clear. Rust enables both
  TE and RE at 9600 8N1 for [Cubic identification](../../drivers/sensors/particles.md#h43-identity-and-calibration).
  The register probe checks this after pin setup. A connector TX trace
  and a real H43 reply remain unverified. PA0 follows the supply schedule
  and is never pulsed for recovery. The stock
  diagnostic port uses USART6 at 115200 baud. Rust reserves that pair.
- I2C1 at 400 kHz serves the [EEPROM](../../drivers/storage/eeprom.md) at `0x50` and
  [RFID](../../drivers/storage/rfid.md) at `0x28`. The [reader selection](../../../mcu/apps/purifier/src/storage/tag_task.rs)
  tests the alternate reader with a low-to-high PC12 transition. The
  CLRC663-compatible path releases reset low. The alternate register map
  is recognized and left in reset.
- I2C3 at 100 kHz serves [SHT4x-compatible sensing](../../drivers/sensors/climate.md) at
  `0x44` and CKS05T-compatible [touch input](../../apps/purifier/controls.md) at `0x15`.
  The low nibble of register `0x22` gives power, mode, plasma
  and brightness in bit order. PA10 signals a change on the falling edge.
  The Rust climate task also probes `0x58` once for an
  [optional gas sensor](../../drivers/sensors/climate.md#optional-gas-measurements). Gas sensing
  has only been simulated on this bus. No fitted gas sensor has been identified.
  All addresses here are seven-bit values.
- The [SSD1327-compatible OLED](../../drivers/displays/oled.md) uses SPI2 mode 0 at
  4.5 MHz in this build. The [Rust driver](../../../mcu/boards/purifier-boards/src/drivers/oled.rs)
  sends via DMA1 stream 4. The reset pulse is on PB14.
  PC6 selects commands or data. These two pins exchange roles relative to the 3H.
- The stock air-quality light uses three channels at 100 Hz, the
  light behind the keys two more at 200 Hz. The buzzer also switches PA1. The color of each channel has no physical confirmation.

## Verification

The [register probe](../../../sim/cortexsim/examples/check_elf.rs) runs the
compiled Rust application through initialization, exercises the
[motor profile](../../../mcu/products/purifier/meb1/motor.rs) and injects feedback
and contact interrupts. See [board checks](../../../mcu/boards/purifier-boards/PORTS.md)
for reproduction and [simulation tests](../../../sim/cortexsim/README.md)
for application behavior. These are simulator results. Physical wiring,
external bias, motor response and connector order require separate evidence.
