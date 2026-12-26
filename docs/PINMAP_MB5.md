# Xiaomi Smart Air Purifier 4 pin map (mb5)

[Documentation](README.md) · [Board comparison](PURIFIER_PROFILES.md) · [3H](PINMAP_AC-M6-B01.md) · [Elite](PINMAP_MEB1.md) · [4 Pro](PINMAP_VB4.md) · [Smartmi](PINMAP_ZA1.md)

**`zhimi.airp.mb5` · stock MCU 0023 · application vectors `0x08008000`.**
Firmware inference confirms **31 configured GPIOs**. The reset trace to
`0x0801EF1A` covers 30 of 39 GPIO initialization sites. The other nine
reconfigure existing pins in isolated execution. The simulated GD32F30x
board uses the STM32F103RC peripheral descriptions with a Cortex-M4F
target. The precise MCU marking on this board remains unverified.

## Pin table

Direction is relative to the MCU. Stock init is the flash address of the
GPIO configuration call. Pins can share a call. PP means push-pull and
OD means open-drain. SCL is readable for clock stretching. The GPIO mode
column describes the stock mux. EXTI lines, reserved functions and held
levels describe the [Rust binding](../mcu/boards/purifier-boards/src/board/mb5.rs).
Reserved pins retain their mode with the peripheral idle.

The table uses STM32 peripheral names. The F1-style mux uses fixed AF
routes and floating UART RX inputs. AFIO_MAPR `0x02000000` keeps SWD on
PA13/PA14 and frees the JTAG pins, including PA15 and PB4. Output speed
is the 2 MHz GPIO setting unless marked otherwise. This setting describes
the pad driver, independently of the bus bit rate.

| Pin | Direction | GPIO mode | Signal | Role | Stock init |
| --- | --- | --- | --- | --- | --- |
| PA0 | In | Floating | `EXTI0` | Fan feedback (FG), falling edge | `0x0801893A` |
| PA1 | Out | AF PP | `TIM2_CH2` | Fan clock, active high | `0x0801892C` |
| PA2 | Out | AF PP | `USART2_TX` | Diagnostic TX, reserved | `0x08018DD2` |
| PA3 | In | Floating | `USART2_RX` | Diagnostic RX, reserved | `0x08018DDE` |
| PA5 | Out | GPIO PP | `GPIO` | Held high, load unknown | `0x0801881A` |
| PA6 | Out | AF PP | `TIM3_CH1` | Air-quality indicator, probably green | `0x0801880C` |
| PA7 | Out | AF PP | `TIM3_CH2` | Air-quality indicator, reserved | `0x080187FE` |
| PA9 | Out | AF PP | `USART1_TX` | MIIO to Wi-Fi module, 115200 baud | `0x08018E36` |
| PA10 | In | Floating | `USART1_RX` | MIIO from Wi-Fi module | `0x08018E44` |
| PA11 | Out | GPIO PP | `GPIO` | Held high, load unknown | `0x08018834` |
| PA15 | Out | GPIO PP | `GPIO` | Particle sensor control, low = asleep | `0x08018882` |
| PB0 | Out | AF PP | `TIM3_CH3` | Air-quality indicator, probably red | `0x080187F0` |
| PB4 | In | Pull-up | `EXTI4` | Filter door, high = open | `0x0801899A` |
| PB6 | I/O | AF OD | `I2C1_SCL` | Climate sensor, EEPROM and RFID clock | `0x08018906` |
| PB7 | I/O | AF OD | `I2C1_SDA` | Climate sensor, EEPROM and RFID data | `0x08018906` |
| PB8 | Out | GPIO PP | `GPIO` | RFID reset, active high for the CLRC663 path | `0x080188AA` |
| PB10 | In | Pull-up | `EXTI10` | Key 0, power, active low | `0x0801896C` |
| PB11 | In | Pull-up | `GPIO` | Key 1, mode, active low, polled | `0x0801897C` |
| PB12 | Out | GPIO PP | `GPIO` | OLED chip select, active low | `0x080188BA` |
| PB13 | Out | AF PP | `SPI2_SCK` | OLED serial clock | `0x080188E8` |
| PB14 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data | `0x080188CA` |
| PB15 | Out | AF PP | `SPI2_MOSI` | OLED commands and pixels | `0x080188F8` |
| PC3 | Out | GPIO PP | `GPIO` | Motor auxiliary output, low after the lid switched the unit off | `0x08018914` |
| PC6 | Out | GPIO PP | `GPIO` | OLED reset, active low | `0x080188D8` |
| PC7 | Out | GPIO PP | `GPIO` | Motor auxiliary output, held high | `0x0801884E` |
| PC8 | Out | AF PP | `TIM8_CH3` | [Buzzer](DRIVER_BUZZER.md#elite-4-4-pro-and-smartmi) | `0x08018868` |
| PC10 | Out | AF PP | `UART4_TX` | Particle sensor TX, 9600 baud | `0x08018E92` |
| PC11 | In | Floating | `UART4_RX` | Particle sensor frames | `0x08018EA0` |
| PC12 | In | Pull-up | `GPIO` | Key 2, display brightness, active low, polled | `0x0801898C` |
| PC13 | Out | GPIO PP | `GPIO` | [Ionizer](MIIO_PARITY.md#ionizer-plasma-and-uv), high = on | `0x080189B8` |
| PD2 | In | Pull-up | `EXTI2` | Upper lid, high = open | `0x080189A8` |

## Clocks, motor and contacts

The [clock setup](../mcu/boards/purifier-boards/src/clocks/mod.rs) uses
HSE 16 MHz / 2 × 9. SYSCLK, APB2 and timer kernels run at 72 MHz,
APB1 at 36 MHz. TIM5 supplies the 1 MHz Embassy tick.

- PA1 is TIM2 channel 2 (GD32 TIMER1 channel 1). The stock PWM routine
  at `0x08015D7C` uses `N = floor(1000000 / floor(RPM / 4))` for
  positive requests. At 450 RPM, PSC = 71, ARR = 8927 and CCR2 = 4463.
  PA0 feeds IRQ 6 (`0x08031170`). The reported 900 RPM for 225 falling
  edges in one second implies 15 counted edges per revolution.
- The stock recovery path at `0x080088EC–0x08008900` raises PC3 then
  PC7. Their electrical roles remain uncertain. Rust holds both high
  and disables the PWM channel to stop.
- PB4 and PD2 identify the filter door and upper lid separately
  (`0x0800A582` and `0x0800A5A0`). A rising edge on either input causes
  the [Rust interrupt](../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
  to stop PWM and latch the opening. The supervisor also reads both levels.

## Buses and panel

- USART1 carries MIIO. UART4 (GD32 UART3) receives
  [particle frames](DRIVER_PMS.md). Stock uses DMA2 channel 3 for RX
  and raises PA15 at `0x080178F0`. Rust buffers the UART by interrupt and
  drives PA15 with the sensor's schedule. The stock USART2 console runs at 115200 baud.
- I2C1 (GD32 I2C0) runs at 100 kHz on PB6/PB7. Its seven-bit addresses
  are `0x50` for [EEPROM](DRIVER_EEPROM.md), `0x28` for
  [RFID](DRIVER_RFID.md) and `0x44` for the [SHT4x-compatible sensor](DRIVER_TH.md).
  The stock reader reset path uses PB8 at `0x08016684`.
- The [SSD1327-compatible panel](DRIVER_OLED.md) uses SPI2 mode 0 at
  1.125 MHz with the same five OLED pins as the 3H. Stock uses DMA1
  channel 5. Rust uses blocking TX. TIM3 indicator channel colors remain
  uncertain.
- The [key handler](PANEL_INPUT.md) maps PB10, PB11 and PC12 to IDs
  0, 1 and 2. Rust latches the falling edge of PB10 and polls the other
  two. PC13 is the ionizer.

## Verification

The [register probe](../mcu/boards/purifier-boards/check_elf.py) runs the
compiled Rust application through initialization, exercises the
[motor profile](../mcu/crates/profiles/src/motor.rs) and injects feedback
and contact interrupts. See [board checks](../mcu/boards/purifier-boards/PORTS.md)
for reproduction and [simulation tests](../sim/cortexsim/tests/four_boards/main.rs)
for application behavior. These are simulator results. Physical wiring,
external bias, motor response and connector order require separate evidence.
