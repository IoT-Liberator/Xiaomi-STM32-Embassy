# Xiaomi Smart Air Purifier 4 Pro pin map (vb4)

[Documentation](README.md) · [Board comparison](PURIFIER_PROFILES.md) · [3H](PINMAP_AC-M6-B01.md) · [Elite](PINMAP_MEB1.md) · [4](PINMAP_MB5.md) · [Smartmi](PINMAP_ZA1.md)

**`zhimi.airp.vb4` · stock MCU 0027 · application vectors `0x08008000`.**
Firmware inference confirms **32 configured GPIOs**. The reset trace to
`0x080202AA` covers 31 of 40 GPIO initialization sites. The other nine
reconfigure existing pins in isolated execution. U2 on the
[photographed AC-M15-SC_B01 rev 1.5 board](https://github.com/dhewg/esphome-miot/wiki/Xiaomi-Smart-Air-Purifier-4-Pro)
is marked GD32F303RCT6. The marking identifies that example. The
simulator uses STM32F103RC peripheral descriptions and a Cortex-M4F target.

## Pin table

Direction is relative to the MCU. Stock init is the flash address of the
GPIO configuration call. Pins can share a call. PP means push-pull and
OD means open-drain. SCL is readable for clock stretching. The GPIO mode
column describes the stock mux. EXTI lines, reserved functions and held
levels describe the [Rust binding](../mcu/boards/purifier-ports/src/board.rs).
Reserved pins retain their mode with the peripheral idle.

The table uses STM32 peripheral names. The F1-style mux uses fixed AF
routes and floating UART RX inputs. AFIO_MAPR `0x02000000` keeps SWD on
PA13/PA14 and frees the JTAG pins, including PA15 and PB4. Output speed
is the 2 MHz GPIO setting unless marked otherwise. This setting describes
the pad driver, independently of the bus bit rate.

| Pin | Direction | GPIO mode | Signal | Role | Stock init |
| --- | --- | --- | --- | --- | --- |
| PA1 | Out | GPIO PP | `GPIO` | Particle sensor control, low = asleep | `0x08019E8A` |
| PA2 | Out | AF PP | `USART2_TX` | Particle sensor TX, 9600 baud | `0x0801A530` |
| PA3 | In | Floating | `USART2_RX` | Particle sensor frames | `0x0801A53C` |
| PA5 | In | Pull-up | `EXTI5` | Upper lid, high = open | `0x08019FAC` |
| PA9 | Out | AF PP | `TIM1_CH2` | Air-quality indicator, reserved | `0x08019DF2` |
| PA10 | Out | AF PP | `TIM1_CH3` | Air-quality indicator, probably green | `0x08019E02` |
| PA11 | Out | AF PP | `TIM1_CH4` | Air-quality indicator, probably red | `0x08019DE2` |
| PA15 | Out | GPIO PP | `GPIO` | Held high, load unknown | `0x08019E1C` |
| PB0 | In | Pull-up | `GPIO` | Key 2, display brightness, active low, polled | `0x08019F90` |
| PB2 | Out | GPIO PP | `GPIO` | RFID reset, active high for the CLRC663 path | `0x08019EAC` |
| PB4 | Out | GPIO PP | `GPIO` | Motor auxiliary output, held high | `0x08019E52` |
| PB5 | Out | GPIO PP | `GPIO` | Motor auxiliary output, low after the lid switched the unit off | `0x08019F16` |
| PB6 | In | Pull-up | `GPIO` | Key 1, mode, active low, polled | `0x08019F82` |
| PB7 | In | Pull-up | `EXTI7` | Key 0, power, active low | `0x08019F74` |
| PB8 | Out | AF PP | `TIM4_CH3` | Fan clock, active high | `0x08019F30` |
| PB9 | In | Floating | `EXTI9` | Fan feedback (FG), falling edge | `0x08019F40` |
| PB10 | I/O | AF OD | `I2C2_SCL` | Climate sensor, EEPROM and RFID clock | `0x08019F08` |
| PB11 | I/O | AF OD | `I2C2_SDA` | Climate sensor, EEPROM and RFID data | `0x08019F08` |
| PB12 | Out | GPIO PP | `GPIO` | OLED chip select, active low | `0x08019EBC` |
| PB13 | Out | AF PP | `SPI2_SCK` | OLED serial clock | `0x08019EE8` |
| PB14 | Out | GPIO PP | `GPIO` | Tone sequence auxiliary output, high from the first tone on | `0x08019E7C` |
| PB15 | Out | AF PP | `SPI2_MOSI` | OLED commands and pixels | `0x08019EF8` |
| PC4 | In | Pull-up | `EXTI4` | Filter door, high = open | `0x08019F9E` |
| PC6 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data | `0x08019ECA` |
| PC7 | Out | GPIO PP | `GPIO` | OLED reset, active low | `0x08019ED8` |
| PC8 | Out | GPIO PP | `GPIO` | Held high from the first instructions on. Most likely the supply of the Wi-Fi module | `0x08019E38` |
| PC9 | Out | AF PP | `TIM8_CH4` | Buzzer | `0x08019E6C` |
| PC10 | Out | AF PP | `UART4_TX` | MIIO to Wi-Fi module, 115200 baud | `0x0801A48C` |
| PC11 | In | Floating | `UART4_RX` | MIIO from Wi-Fi module | `0x0801A49A` |
| PC12 | Out | AF PP | `UART5_TX` | Diagnostic TX, reserved | `0x0801A432` |
| PC13 | Out | GPIO PP | `GPIO` | [Ionizer](MIIO_PARITY.md#ionizer-plasma-and-uv), high = on | `0x08019FBC` |
| PD2 | In | Floating | `UART5_RX` | Diagnostic RX, reserved | `0x0801A43E` |

## Clocks, motor and contacts

The [clock adapter](../mcu/boards/purifier-ports/src/board/clocks.rs)
uses internal 8 MHz / 2 × 18 with the GD32 PLL extension. SYSCLK, APB2
and timer kernels run at 72 MHz, APB1 at 36 MHz. TIM5 supplies the 1 MHz
Embassy tick. Peripheral divisors use the final clock rates.

- PB8 is TIM4 channel 3 (GD32 TIMER3 channel 2). The stock routine at
  `0x080163AE` uses `N = floor(125000 / floor(RPM / 4))` for positive
  requests. The timer actually counts at 72 MHz / 577. At 490 RPM,
  PSC = 576, ARR = 1023 and CCR3 = 511 produce about 121.86 Hz.
  The recovery path at `0x08008926–0x0800893A` raises PB5 then PB4.
  The electrical action of these auxiliary signals remains uncertain.
- PB9 counts falling edges (stock IRQ 23 at `0x08030840`). A simulated
  225 edges in one second yields 900 RPM, implying 15 counted edges per
  revolution. In Rust, [EXTI9_5](../mcu/boards/purifier-ports/src/board/interrupts.rs)
  handles PB9, PB7 and PA5 from a single pending snapshot.
- PC4 and PA5 high indicate an open filter door and upper lid respectively
  (`0x0800A9CE` and `0x0800A9EC`). The Rust handlers stop PWM and latch
  the opening on either rising edge. The supervisor also checks both levels.
- The [simulated TIM3 deadline](../mcu/boards/purifier-ports/src/board/deadline.rs)
  starts on the first drive call. PSC = 7199 and ARR = 1499 give 150 ms.
  The IRQ stops PWM and latches a failure. Masking the IRQ can delay this
  stop. No independent timer gate has been established on this board.

## Buses and panel

- UART4 (GD32 UART3) carries MIIO. USART2 receives
  [particle frames](DRIVER_PMS.md). Stock uses DMA1 channel 6 for RX
  and raises PA1 at `0x080189F4`. Rust buffers the UART by interrupt and
  drives PA1 with the sensor's schedule. The stock UART5 console runs at 115200 baud.
- I2C2 (GD32 I2C1) runs at 100 kHz on PB10/PB11. Its seven-bit addresses
  are `0x50` for [EEPROM](DRIVER_EEPROM.md), `0x28` for
  [RFID](DRIVER_RFID.md) and `0x44` for the [SHT4x-compatible sensor](DRIVER_TH.md).
  The stock reader reset path uses PB2 at `0x08017796`.
- The [SSD1327-compatible panel](DRIVER_OLED.md) uses SPI2 mode 0 at
  1.125 MHz. Stock uses DMA1 channel 5. Rust uses blocking TX. D/C is
  PC6, reset is PC7 and PB14 belongs to the tone sequence. TIM1 indicator
  channel colors remain uncertain.
- The [key handler](PANEL_INPUT.md) maps PB7, PB6 and PB0 to IDs 0, 1
  and 2. Rust latches the falling edge of PB7 and polls the others.
  PC13 is the ionizer.

## Verification

The [register probe](../mcu/boards/purifier-ports/check_elf.py) runs the
compiled Rust application through initialization, exercises the
[motor profile](../mcu/crates/profiles/src/motor.rs) and injects feedback
and contact interrupts. See [board checks](../mcu/boards/purifier-ports/PORTS.md)
for reproduction and [simulation tests](../sim/cortexsim/tests/four_boards/main.rs)
for application behavior. On [one unit](UNITS.md) sensors, display, keys, fan and filter
reader worked with these assignments. External bias and connector order
require separate evidence.
