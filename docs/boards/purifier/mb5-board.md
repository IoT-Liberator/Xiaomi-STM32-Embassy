# Xiaomi Smart Air Purifier 4 pin map (mb5)

[4 product](../../products/purifier/mb5.md) · [Board declaration](../../../mcu/boards/purifier/mb5_board.rs) · [Pin assignments](../../../mcu/boards/purifier/mb5_board/pins.rs) · [Processor profiles](../../processors/README.md)

[Documentation](../../README.md) · [Board comparison](../../apps/purifier/README.md) · [3H](ac-m6-b01.md) · [Elite](meb1-board.md) · [4 Pro](ac-m15-sc-b01.md) · [Smartmi](za1-board.md)

**`zhimi.airp.mb5` · stock MCU 0023 · application vectors `0x08008000`.**
The original configures **31 GPIOs**. The simulated GD32F30x
board uses the STM32F103RC peripheral descriptions with a Cortex-M4F
target. The precise MCU marking on this board remains unverified.

## Pin table

Direction is relative to the MCU. PP means push-pull and
OD means open-drain. SCL is readable for clock stretching. The GPIO mode
column describes the stock mux. EXTI lines, reserved functions and held
levels describe the [Rust binding](../../../mcu/boards/purifier/mb5_board/pins.rs).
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
| PA2 | Out | AF PP | `USART2_TX` | Diagnostic TX, reserved |
| PA3 | In | Floating | `USART2_RX` | Diagnostic RX, reserved |
| PA5 | Out | GPIO PP | `GPIO` | Held high, load unknown |
| PA6 | Out | AF PP | `TIM3_CH1` | Air-quality indicator, probably green |
| PA7 | Out | AF PP | `TIM3_CH2` | Air-quality indicator, reserved |
| PA9 | Out | AF PP | `USART1_TX` | MIIO to Wi-Fi module, 115200 baud |
| PA10 | In | Floating | `USART1_RX` | MIIO from Wi-Fi module |
| PA11 | Out | GPIO PP | `GPIO` | Held high, load unknown |
| PA15 | Out | GPIO PP | `GPIO` | Particle sensor control, driven low during scheduled sleep |
| PB0 | Out | AF PP | `TIM3_CH3` | Air-quality indicator, probably red |
| PB4 | In | Pull-up | `EXTI4` | Filter door, high = open |
| PB6 | I/O | AF OD | `I2C1_SCL` | Climate sensor, EEPROM and RFID clock |
| PB7 | I/O | AF OD | `I2C1_SDA` | Climate sensor, EEPROM and RFID data |
| PB8 | Out | GPIO PP | `GPIO` | RFID reset, active high for the CLRC663 path |
| PB10 | In | Pull-up | `EXTI10` | Key 0, power, active low |
| PB11 | In | Pull-up | `GPIO` | Key 1, mode, active low, polled |
| PB12 | Out | GPIO PP | `GPIO` | OLED chip select, active low |
| PB13 | Out | AF PP | `SPI2_SCK` | OLED serial clock. Rust selects 10 MHz output mode |
| PB14 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data |
| PB15 | Out | AF PP | `SPI2_MOSI` | OLED commands and pixels. Rust selects 10 MHz output mode |
| PC3 | Out | GPIO PP | `GPIO` | Motor auxiliary output, low after the lid switched the unit off |
| PC6 | Out | GPIO PP | `GPIO` | OLED reset, active low |
| PC7 | Out | GPIO PP | `GPIO` | Motor auxiliary output, held high |
| PC8 | Out | AF PP | `TIM8_CH3` | [Buzzer](../../drivers/inputs/buzzer.md#elite-4-4-pro-and-smartmi) |
| PC10 | Out | AF PP | `UART4_TX` | Particle sensor TX, 9600 baud |
| PC11 | In | Floating | `UART4_RX` | Particle sensor frames |
| PC12 | In | Pull-up | `GPIO` | Key 2, display brightness, active low, polled |
| PC13 | Out | GPIO PP | `GPIO` | [Ionizer](../../protocols/miio/properties.md#ionizer-plasma-and-uv), high = on |
| PD2 | In | Pull-up | `EXTI2` | Upper lid, high = open |

## Clocks, motor and contacts

The [clock setup](../../../mcu/boards/purifier-boards/src/clocks/mod.rs) uses
HSE 16 MHz / 2 × 9. SYSCLK, APB2 and timer kernels run at 72 MHz,
APB1 at 36 MHz. TIM5 supplies the 1 MHz Embassy tick.

- PA1 is TIM2 channel 2 (GD32 TIMER1 channel 1). Stock uses `N = floor(1000000 / floor(RPM / 4))` for
  positive requests. At 450 RPM, PSC = 71, ARR = 8927 and CCR2 = 4463.
  PA0 feeds IRQ 6. The reported 900 RPM for 225 falling
  edges in one second implies 15 counted edges per revolution.
- To recover, stock raises PC3 then PC7. Their electrical roles remain uncertain.
  Rust holds PC7 high. The motor executor drives PC3 and can lower it once
  the fan clock has stopped.
- PB4 and PD2 identify the filter door and upper lid separately.
  A rising edge on either input causes
  the [Rust interrupt](../../../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
  to stop PWM and latch the opening. The supervisor also reads both levels.

## Buses and panel

- USART1 carries MIIO. UART4 (GD32 UART3) receives
  [particle frames](../../drivers/sensors/particles.md). Stock uses DMA2 channel 3 for RX
  and raises PA15. Rust buffers the UART by interrupt and
  drives PA15 with the sensor's schedule. The stock USART2 console runs at 115200 baud.
- I2C1 (GD32 I2C0) runs at 100 kHz on PB6/PB7. Its seven-bit addresses
  are `0x50` for [EEPROM](../../drivers/storage/eeprom.md), `0x28` for
  [RFID](../../drivers/storage/rfid.md) and `0x44` for the [SHT4x-compatible sensor](../../drivers/sensors/climate.md).
  Stock resets the reader with PB8.
- The [SSD1327-compatible panel](../../drivers/displays/oled.md) uses SPI2 mode 0 at
  4.5 MHz with the same five OLED pins as the 3H. Stock and the
  [Rust driver](../../../mcu/boards/purifier-boards/src/drivers/oled.rs) use
  DMA1 channel 5 for TX. TIM3 indicator channel colors remain
  uncertain.
- The [key handler](../../apps/purifier/controls.md) maps PB10, PB11 and PC12 to IDs
  0, 1 and 2. Rust latches the falling edge of PB10 and polls the other
  two. PC13 is the ionizer.

## Verification

The [register probe](../../../sim/cortexsim/examples/check_elf.rs) runs the
compiled Rust application through initialization, exercises the
[motor profile](../../../mcu/products/purifier/mb5/motor.rs) and injects feedback
and contact interrupts. See [board checks](../../../mcu/boards/purifier-boards/PORTS.md)
for reproduction and [simulation tests](../../../sim/cortexsim/README.md)
for application behavior. These are simulator results. Physical wiring,
external bias, motor response and connector order require separate evidence.

## Particle UART evidence

The 0023 pin configuration enables TX and RX. The [Cubic driver](../../drivers/sensors/particles.md#recovery-and-sleep)
tries Wake on UART4 first. A missing measurement permits the existing
1.1 s low pulse on PA15. The simulation tests the timing and resumption
separately. The electrical role and physical efficacy still need confirmation.
