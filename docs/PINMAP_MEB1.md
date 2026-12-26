# Xiaomi Smart Air Purifier Elite pin map (meb1)

[Documentation](README.md) · [Board comparison](PURIFIER_PROFILES.md) · [3H](PINMAP_AC-M6-B01.md) · [4](PINMAP_MB5.md) · [4 Pro](PINMAP_VB4.md) · [Smartmi](PINMAP_ZA1.md)

**`zhimi.airp.meb1` · stock MCU 0057 · application vectors `0x08008000`.**
Firmware inference confirms 36 configured GPIOs. The reset trace covers
26 of 30 initialization sites. The other four reconfigure PA15/PB10 and
PA8/PC9 in isolated execution. All 19 alternate functions match the
STM32F412RE HAL. The package marking remains unverified.

PB3 and PC11 drive the UV lamp and the plasma stage. They are high only
[while the fan runs behind a closed door](MIIO_PARITY.md#ionizer-plasma-and-uv).

## Pin table

Direction is relative to the MCU. Stock init is the flash address of the
GPIO configuration call. Pins can share a call. PP means push-pull and
OD means open-drain. SCL is readable for clock stretching. The GPIO mode
column describes the stock mux. EXTI lines, reserved functions and held
levels describe the [Rust binding](../mcu/boards/purifier-boards/src/board/meb1.rs).
Reserved pins retain their mode with the peripheral idle.

AF numbers use the STM32F4 convention. The default here is low output
speed with no internal pull. PA13 and PA14 retain their debug functions.

| Pin | Direction | GPIO mode | Signal | Role | Stock init |
| --- | --- | --- | --- | --- | --- |
| PA0 | Out | GPIO PP | `GPIO` | Particle sensor control, high while the unit is on | `0x0801C0AE` |
| PA1 | Out | GPIO PP | `GPIO` | Strikes the chime, 6 ms high for each note | `0x0801C0AE` |
| PA2 | Out | AF7 PP, very high | `USART2_TX` | Particle sensor TX mux, transmitter disabled | `0x0801CB7C` |
| PA3 | In | AF7 PP, very high | `USART2_RX` | Particle sensor frames, 9600 baud | `0x0801CB7C` |
| PA5 | In | Input, pull-up | `EXTI5` | Open contact, high = stop. Both edges in stock, rising in Rust | `0x0801C0C4` |
| PA7 | Out | AF9 PP | `TIM14_CH1` | Pitch of the [chime](DRIVER_BUZZER.md#elite-4-4-pro-and-smartmi) | `0x0801C950` |
| PA8 | I/O | AF4 OD, pull-up | `I2C3_SCL` | Climate sensor and touch clock | `0x080139BA` |
| PA9 | Out | AF1 PP | `TIM1_CH2` | [Air-quality light](MIIO_PARITY.md#lights) | `0x0801C820` |
| PA10 | In | Input | `EXTI10` | Touch interrupt, falling edge | `0x0801C124` |
| PA11 | Out | AF8 PP, very high | `USART6_TX` | Diagnostic TX, reserved | `0x0801CC24` |
| PA12 | In | AF8 PP, very high | `USART6_RX` | Diagnostic RX, reserved | `0x0801CC24` |
| PA15 | Out | AF1 PP | `TIM2_CH1` | [Light behind the keys](MIIO_PARITY.md#lights) | `0x0801C894` |
| PB1 | Out | GPIO PP | `GPIO` | Probable touch reset, held high | `0x0801C0DE` |
| PB3 | Out | GPIO PP, pull-down | `GPIO` | UV lamp, high = on | `0x0801C110` |
| PB4 | In | Input | `EXTI4` | Fan feedback (FG), falling edge | `0x0801C14E` |
| PB5 | Out | AF2 PP | `TIM3_CH2` | Fan clock, active low | `0x0801C8D2` |
| PB6 | Out | AF7 PP, very high | `USART1_TX` | MIIO to Wi-Fi module, 115200 baud | `0x0801CAD6` |
| PB7 | In | AF7 PP, very high | `USART1_RX` | MIIO from Wi-Fi module | `0x0801CAD6` |
| PB8 | I/O | AF4 OD, pull-up | `I2C1_SCL` | EEPROM and RFID clock | `0x0801392E` |
| PB9 | I/O | AF4 OD, pull-up | `I2C1_SDA` | EEPROM and RFID data | `0x0801392E` |
| PB10 | Out | AF1 PP | `TIM2_CH3` | [Light behind the keys](MIIO_PARITY.md#lights) | `0x0801C876` |
| PB12 | Out | GPIO PP, pull-up | `GPIO` | OLED chip select, active low | `0x0801C0F8` |
| PB13 | Out | AF5 PP | `SPI2_SCK` | OLED serial clock | `0x0801C34C` |
| PB14 | Out | GPIO PP | `GPIO` | OLED reset, active low | `0x0801C0DE` |
| PB15 | Out | AF5 PP | `SPI2_MOSI` | OLED commands and pixels | `0x0801C34C` |
| PC0 | Out | GPIO PP | `GPIO` | Release of the motor, low from an open door until the motor runs again | `0x0801C05E` |
| PC6 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data | `0x0801C05E` |
| PC7 | Out | AF3 PP | `TIM8_CH2` | [Air-quality light](MIIO_PARITY.md#lights) | `0x0801C912` |
| PC8 | Out | AF3 PP | `TIM8_CH3` | [Air-quality light](MIIO_PARITY.md#lights) | `0x0801C912` |
| PC9 | I/O | AF4 OD, pull-up | `I2C3_SDA` | Climate sensor and touch data | `0x0801399C` |
| PC10 | Out | GPIO PP | `GPIO` | Held high, load unknown | `0x0801C05E` |
| PC11 | Out | GPIO PP | `GPIO` | Plasma stage, high = on | `0x0801C05E` |
| PC12 | Out | GPIO PP | `GPIO` | RFID reset, reader-dependent polarity | `0x0801C05E` |
| PC13 | Out | GPIO PP | `GPIO` | Held high, load unknown | `0x0801C05E` |
| PC14 | Out | GPIO PP, pull-up | `GPIO` | Follows a stored option in stock, held high, load unknown | `0x0801C078` |
| PD2 | Out | GPIO PP | `GPIO` | Supply of the motor, high 300 ms before the clock starts, low after it stops | `0x0801C13C` |

## Clocks and motor

The [clock setup](../mcu/boards/purifier-boards/src/clocks/mod.rs) uses
HSI16 with PLL M = 16, N = 144 and P = 2. SYSCLK, APB2 and timer kernels
run at 72 MHz, APB1 at 36 MHz. TIM5 supplies 1 MHz Embassy time. TIM2
belongs to the backlight pin pair.

- PB5 is the active-low TIM3 channel 2 output (setup `0x0801C4D8`).
  Stock `0x0801325E–0x080132BA` preserves half-hertz targets. For a
  positive request, `N = floor(4000000 / RPM)`. At 470 RPM, PSC = 71,
  ARR = 8509 and CCR2 = 4255, giving about 117.51 Hz.
- PB4 counts falling edges on IRQ 10. The stock counter at `0x0800FB32`
  and a TIM7 window of 100 × 10 ms give a scale of four RPM per edge/s,
  equivalent to 15 counted edges per revolution.
- PA5 high clears the running state and lowers PC0 at `0x0800AA08`.
  The stock motor sequence also uses PD2 (`0x0800E320–0x0800E350`).
  The identity of the protected cover and the electrical action of PC0
  and PD2 are uncertain. The [Rust interrupt](../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
  disables the PWM on opening and latches the event for the supervisor.

## Buses and panel

- USART1 carries MIIO. USART2 receives [particle frames](DRIVER_PMS.md)
  on PA3. Its TX pad is mapped even though TE is clear. The stock
  diagnostic port uses USART6 at 115200 baud. Rust reserves that pair.
- I2C1 at 400 kHz serves the [EEPROM](DRIVER_EEPROM.md) at `0x50` and
  [RFID](DRIVER_RFID.md) at `0x28`. The [reader selection](../mcu/apps/purifier/src/storage/tag.rs)
  tests the alternate reader with a low-to-high PC12 transition. The
  CLRC663-compatible path releases reset low. The alternate register map
  is recognized and left in reset.
- I2C3 at 100 kHz serves [SHT4x-compatible sensing](DRIVER_TH.md) at
  `0x44` and CKS05T-compatible [touch input](PANEL_INPUT.md) at `0x15`.
  The low nibble of register `0x22` gives power, mode, plasma
  and brightness in bit order. PA10 signals a change on the falling edge.
  All addresses here are seven-bit values.
- The [SSD1327-compatible OLED](DRIVER_OLED.md) uses SPI2 mode 0 at
  2.25 MHz, blocking TX in Rust. The reset pulse at `0x08016010–0x0801603E`
  is on PB14. The command and data paths at `0x08015A10` and `0x08015A9A`
  drive PC6. These two pins exchange roles relative to the 3H.
- The stock indicator task (`0x0800DED8`) uses three channels at 100 Hz, the
  light behind the keys (`0x0800E1E4`) two more at 200 Hz. The buzzer path (`0x0801312A`)
  also switches PA1. The color of each channel has no physical confirmation.

## Verification

The [register probe](../mcu/boards/purifier-boards/check_elf.py) runs the
compiled Rust application through initialization, exercises the
[motor profile](../mcu/crates/profiles/src/motor.rs) and injects feedback
and contact interrupts. See [board checks](../mcu/boards/purifier-boards/PORTS.md)
for reproduction and [simulation tests](../sim/cortexsim/tests/four_boards/main.rs)
for application behavior. These are simulator results. Physical wiring,
external bias, motor response and connector order require separate evidence.
