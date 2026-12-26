# Smartmi Air Purifier pin map (za1)

[Documentation](README.md) · [Board comparison](PURIFIER_PROFILES.md) · [3H](PINMAP_AC-M6-B01.md) · [Elite](PINMAP_MEB1.md) · [4](PINMAP_MB5.md) · [4 Pro](PINMAP_VB4.md)

**`zhimi.airpurifier.za1` · stock MCU 0021 · application vectors `0x08002000`.**
Firmware inference confirms **29 configured GPIOs**. The reset trace with
PC15 released reaches all 27 GPIO initialization sites before the first
SVC at `0x08010012`. The simulated GD32F30x board uses STM32F103RE
peripheral descriptions with a Cortex-M4F target. The precise MCU marking
and physical SRAM capacity remain unverified.

## Pin table

Direction is relative to the MCU. Stock init is the flash address of the
GPIO configuration call. Pins can share a call. PP means push-pull and
OD means open-drain. SCL is readable for clock stretching. The GPIO mode
column describes the stock mux. EXTI lines, reserved functions and held
levels describe the [Rust binding](../mcu/boards/purifier-boards/src/board/za1.rs).
Reserved pins retain their mode with the peripheral idle.

The table uses STM32 peripheral names. The F1-style mux uses fixed AF
routes and floating UART RX inputs. AFIO_MAPR `0x02000000` keeps SWD on
PA13/PA14 and frees the JTAG pins, including PA15 and PB4. Output speed
is the 2 MHz GPIO setting unless marked otherwise. This setting describes
the pad driver, independently of the bus bit rate.

| Pin | Direction | GPIO mode | Signal | Role | Stock init |
| --- | --- | --- | --- | --- | --- |
| PA0 | In | Floating | `EXTI0` | Fan feedback (FG), falling edge | `0x08010CEC` |
| PA1 | Out | AF PP | `TIM2_CH2` | Fan clock, active high | `0x08010CDE` |
| PA2 | Out | AF PP | `USART2_TX` | MIIO to Wi-Fi module, 115200 baud | `0x08011170` |
| PA3 | In | Floating | `USART2_RX` | MIIO from Wi-Fi module | `0x0801117C` |
| PA6 | Out | AF PP | `TIM3_CH1` | [Air-quality light](MIIO_PARITY.md#lights) | `0x08010BF0` |
| PA7 | Out | AF PP | `TIM3_CH2` | [Air-quality light](MIIO_PARITY.md#lights) | `0x08010BE2` |
| PA9 | Out | AF PP, 50 MHz | `USART1_TX` | Gesture module TX, 9600 baud | `0x08011114` |
| PA10 | In | Floating | `USART1_RX` | Gesture packets | `0x08011122` |
| PA15 | Out | GPIO PP | `GPIO` | Particle sensor control, high while the unit is on and 2 s longer, and for 2 s after the start | `0x08010C10` |
| PB0 | Out | AF PP | `TIM3_CH3` | [Air-quality light](MIIO_PARITY.md#lights) | `0x08010BD4` |
| PB1 | Out | AF PP | `TIM3_CH4` | [Light behind the keys](MIIO_PARITY.md#lights) | `0x08010BC6` |
| PB4 | In | Floating | `EXTI4` | Filter door, high = open | `0x08010D4C` |
| PB6 | I/O | AF OD | `I2C1_SCL` | EEPROM and RFID clock | `0x08010C98` |
| PB7 | I/O | AF OD | `I2C1_SDA` | EEPROM and RFID data | `0x08010C98` |
| PB8 | Out | GPIO PP | `GPIO` | RFID reset, active high for the CLRC663 path | `0x08010C3C` |
| PB10 | I/O | AF OD | `I2C2_SCL` | Climate and gas sensor clock | `0x08010CA8` |
| PB11 | I/O | AF OD | `I2C2_SDA` | Climate and gas sensor data | `0x08010CA8` |
| PB12 | Out | GPIO PP | `GPIO` | OLED chip select, active low | `0x08010C4C` |
| PB13 | Out | AF PP | `SPI2_SCK` | OLED serial clock | `0x08010C7A` |
| PB14 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data | `0x08010C5C` |
| PB15 | Out | AF PP | `SPI2_MOSI` | OLED commands and pixels | `0x08010C8A` |
| PC2 | Out | GPIO PP | `GPIO` | Held high, load unknown | `0x08010CC6` |
| PC6 | Out | GPIO PP | `GPIO` | OLED reset, active low | `0x08010C6A` |
| PC7 | In | Floating | `EXTI7` | Power/mode key, active high | `0x08010D1C` |
| PC8 | Out | AF PP | `TIM8_CH3` | [Buzzer](DRIVER_BUZZER.md#elite-4-4-pro-and-smartmi) | `0x08010CB8` |
| PC10 | Out | AF PP, 50 MHz | `UART4_TX` | Particle sensor TX, 9600 baud | `0x080111D4` |
| PC11 | In | Floating | `UART4_RX` | Particle sensor frames | `0x080111E2` |
| PC12 | Out | GPIO PP | `GPIO` | Held high, load unknown | `0x08010C20` |
| PC15 | In | Floating | `GPIO` | Brightness key, active low, polled | `0x08010C00` |

## Clocks, motor and contact

The [clock adapter](../mcu/boards/purifier-boards/src/clocks/mod.rs)
uses internal 8 MHz / 2 × 30 with the GD32 PLL extension. SYSCLK, APB2
and timer kernels run at 120 MHz, APB1 at 60 MHz. TIM5 uses PSC = 119
for the 1 MHz Embassy tick. Both I²C buses use explicit FREQ / CCR /
TRISE values of 60 / 300 / 60 after the clock switch.

- PA1 is TIM2 channel 2 (GD32 TIMER1 channel 1). Stock routines at
  `0x0800A75E` and `0x0800A6E8` use `N = floor(125000 / floor(RPM / 4))`
  for positive requests. The timer actually counts at 120 MHz / 961.
  At 420 RPM, PSC = 960, ARR = 1189 and CCR2 = 594.
- PA0 feeds IRQ 6 (`0x08039914`). The reported 900 RPM for 225 falling
  edges in one second implies 15 counted edges per revolution.
- Stock monitors both edges of PB4 and PC7. Rust uses the rising
  edge of each. PB4 high indicates an open filter door. The
  [interrupt handler](../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
  stops PWM and latches the opening. The supervisor also checks the level.
  The external bias on these floating inputs is unknown.

## Buses and panel

- USART2 carries MIIO. UART4 (GD32 UART3) receives H44
  [particle frames](DRIVER_PMS.md). Stock cycles PA15 under timer control
  (`0x0800AB84` and `0x0800ABBE`). Its electrical effect on the sensor
  remains uncertain. Rust holds PA15 low in the model.
- The [panel service](PANEL_INPUT.md) handles five-byte gestures from
  USART1 separately from the PC7 and PC15 buttons. PC7 powers on, advances
  the mode or powers off on a hold. PC15 selects display brightness.
- I2C1 (GD32 I2C0) serves [EEPROM](DRIVER_EEPROM.md) at `0x50` and
  [RFID](DRIVER_RFID.md) at `0x28`. PB8 resets the reader. I2C2 (GD32
  I2C1) serves a [periodic SHT3x-compatible sensor](DRIVER_TH.md) at
  `0x44` and an [SGP30-compatible gas sensor](../mcu/crates/product-inputs/src/gas.rs)
  at `0x58`. Both buses run at 100 kHz. Addresses are seven-bit.
- The [SSD1320-compatible panel](DRIVER_OLED.md) uses SPI2 mode 3 at
  937.5 kHz. Byte columns 16–79 and rows 0–95 cover the 128 × 96 frame.
  The [application](../mcu/apps/purifier/Cargo.toml) selects DMA1
  channel 5 for display TX. USART1 gesture RX uses interrupts so the
  DMA channel is free. TIM3 drives the four lights at 1 kHz. The loads on
  PC2 and PC12 lack physical confirmation.

## Verification

The [register probe](../mcu/boards/purifier-boards/check_elf.py) runs the
compiled Rust application through initialization, exercises the
[motor profile](../mcu/crates/profiles/src/motor.rs) and injects feedback
and contact interrupts. See [board checks](../mcu/boards/purifier-boards/PORTS.md)
for reproduction and [simulation tests](../sim/cortexsim/tests/four_boards/main.rs)
for application behavior. These are simulator results. Physical wiring,
external bias, motor response and connector order require separate evidence.
