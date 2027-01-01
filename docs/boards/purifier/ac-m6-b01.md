# Xiaomi Mi Air Purifier 3H pin map (AC-M6-B01)

[3H product](../../products/purifier/mb3.md) · [Board declaration](../../../mcu/boards/purifier/ac_m6_b01.rs) · [Processor profiles](../../processors/README.md)

[Documentation](../../README.md) · [Board comparison](../../apps/purifier/README.md) · [Elite](meb1-board.md) · [4](mb5-board.md) · [4 Pro](ac-m15-sc-b01.md) · [Smartmi](za1-board.md)

## 1. Scope and evidence

Firmware 0017 for `zhimi.airpurifier.mb3` configures 29 GPIOs.
The inspected board uses an STM32F412RET6 in LQFP64.
The [3H hardware reference](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/HARDWARE_EVIDENCE_3H.md)
identifies the device and connector labels. Bench observations also establish
the three LED colors, the RFID reset behavior, particle sensor traffic and the
relationship between the fan command and feedback at one speed.

The v17 application starts at `0x0800C200` after the slot header at `0x0800C000`.

Pin assignments and electrical properties are not equally certain. In
references to individual claims, [C] means confirmed, [V] marks
a proposed electrical interpretation and [?] marks an unknown load. For example, PC2 is a confirmed motor GPIO. Its exact
electrical action is still uncertain. A GPIO name identifies an MCU pad.
The connector order and any external pulls require separate evidence.

## 2. Clock tree and system

| Resource | v17 setting | Values |
| --- | --- | --- |
| Source and PLL | HSE, M = 8, N = 56, P = 2, Q = 2 | PLLCFGR `0x22400E08` |
| Clocks | HSE 16 MHz inferred, SYSCLK and AHB 56 MHz, APB1 28 MHz, APB2 and timers 56 MHz | CFGR `0x100A`, AHB /1, APB1 /2, APB2 /1 |
| Flash | One wait state, prefetch and instruction/data caches | ACR `0x701` |
| Vectors | Start of the application | VTOR `0x0800C200` |
| Watchdog | IWDG /32, reload `0xFFF` | About 4.1 s at nominal LSI |
| RTC | LSI, LSE unused | BDCR `0x8200` and CSR LSION |
| Tick | SysTick 1 kHz | Reload 55999 |
| Enabled clocks | GPIOA/B/C/H, DMA1/2, timers and buses in §4, PWR, SYSCFG | AHB1ENR `0x00600087`, APB1ENR `0x10A2418A`, APB2ENR `0x4032` |

The PLL ratio, the SysTick reload, three UART divisors (§4.2) and the
7 MHz PWM counter all agree with an external frequency of 16 MHz. The
[Rust clock tree](../../../mcu/boards/purifier/ac_m6_b01.rs) uses that value.

## 3. Pin table (LQFP64, pin-name order)

Direction is relative to the MCU. PP means push-pull and OD means open-drain.
The table reports the stock GPIO mode. All outputs use the low speed setting.
A missing pull means the internal pull is disabled. SCL is driven by the
master with the line readable for clock stretching.

| Pin | Direction | GPIO mode | Signal | Role |
| --- | --- | --- | --- | --- |
| PA0 | In | Input | `EXTI0` | Fan feedback (FG), rising edge, IRQ 6 [C] |
| PA1 | Out | AF2 PP | `TIM5_CH2` | Fan command, variable frequency, active high [C] |
| PA2 | Out | AF7 PP, pull-up | `USART2_TX` | Diagnostic log, connector unknown |
| PA3 | In | AF7 PP, pull-up | `USART2_RX` | Diagnostic RX mux, no consumer identified |
| PA6 | Out | AF9 PP | `TIM13_CH1` | Green air-quality LED, bench observation |
| PA7 | Out | AF9 PP | `TIM14_CH1` | Orange air-quality LED, bench observation |
| PA8 | I/O | AF4 OD, pull-up | `I2C3_SCL` | Touch controller clock |
| PA9 | Out | AF7 PP, pull-up | `USART1_TX` | MIIO to ESP32 IO16, also loader TX |
| PA10 | In | AF7 PP, pull-up | `USART1_RX` | MIIO from ESP32 IO17, also loader RX |
| PA11 | Out | AF8 PP, pull-up | `USART6_TX` | Particle sensor commands. Rust uses this line for H43 identification. |
| PA12 | In | AF8 PP, pull-up | `USART6_RX` | Particle sensor frames |
| PA15 | Out | GPIO PP | `GPIO` | Particle sensor control, high at startup, low pulse restores H43 streaming |
| PB0 | Out | AF2 PP | `TIM3_CH3` | Red air-quality LED, bench observation |
| PB4 | In | Input | `GPIO` | Filter door, high = open [C], Rust also uses EXTI4 |
| PB6 | I/O | AF4 OD, pull-up | `I2C1_SCL` | EEPROM, temperature/humidity and RFID clock |
| PB7 | I/O | AF4 OD, pull-up | `I2C1_SDA` | EEPROM, temperature/humidity and RFID data |
| PB8 | Out | GPIO PP | `GPIO` | RFID reset, high at startup, held low for operation |
| PB9 | Out | GPIO PP | `GPIO` | High at startup, downstream load unknown [?] |
| PB12 | Out | GPIO PP | `GPIO` | OLED chip select, active low |
| PB13 | Out | AF5 PP, pull-up | `SPI2_SCK` | OLED serial clock. Rust selects very high slew |
| PB14 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data |
| PB15 | Out | AF5 PP, pull-up | `SPI2_MOSI` | OLED commands and pixels. Rust selects very high slew |
| PC2 | Out | GPIO PP | `GPIO` | Fan auxiliary output, initially low. Candidate `BRK` [V], see §5 |
| PC6 | Out | GPIO PP | `GPIO` | OLED reset, initially low, released high |
| PC7 | In | Input | `EXTI7` | Touch interrupt, rising edge, IRQ 23 |
| PC8 | Out | AF3 PP | `TIM8_CH3` | Buzzer, PWM mode 1, nominal 50% duty [C] |
| PC9 | I/O | AF4 OD, pull-up | `I2C3_SDA` | Touch controller data |
| PC10 | Out | GPIO PP | `GPIO` | Second particle sensor control, high at startup |
| PC12 | In | Input | `GPIO` | Rear button, polled [C], active low inferred [V] |

Additional package connections outside the 29 configured GPIOs follow.

| Pins | Function |
| --- | --- |
| PA13, PA14 | SWDIO and SWCLK on J9, left at reset configuration |
| PB3 | JTDO/SWO, J9 carries SWO, unused by v17 |
| PH0, PH1 | OSC_IN and OSC_OUT for HSE |
| PA4, PA5, PB1, PB2, PB5, PB10, PC0, PC1, PC3–PC5, PC11, PC13–PC15, PD2 | No application GPIO setup. PB2 also serves as BOOT1. PC14/PC15 are free of LSE use |
| NRST, BOOT0, VBAT, VCAP, supply and ground pins | Dedicated package functions outside the GPIO setup |

## 4. Peripherals

### 4.1 Timers

| Timer | Pin | Stock use |
| --- | --- | --- |
| TIM5_CH2 | PA1 | Fan clock |
| TIM8_CH3 | PC8 | Buzzer |
| TIM13_CH1 | PA6 | Green, index 0 |
| TIM14_CH1 | PA7 | Orange, index 1 |
| TIM3_CH3 | PB0 | Red, index 2 |

The stock PWM mode 1 setup uses a 7 MHz counter.
It sets `ARR = floor(7000000 / Hz) − 1` and `CCR = floor(ARR × duty / 100)`.
The [board declaration](../../../mcu/boards/purifier/ac_m6_b01.rs) groups the
three indicator PWM routes and requests a 10 kHz carrier with 700 preferred
steps. At 56 MHz the [resource plan](../../architecture/resources.md)
sets PSC to 7 and ARR to 699. The
[LED driver](../../../mcu/boards/purifier-boards/src/drivers/lights/mod.rs)
sets zero compare before connecting the pads. The
[buzzer](../../drivers/inputs/buzzer.md) has its own channel. The Embassy time
driver uses TIM2 and the supervisor uses TIM4.

### 4.2 UARTs

All three use 8N1 with no hardware flow control. TX and RX are named from
the STM32 side. The ESP32 receives on IO16 and transmits on IO17.

| Port | Pins TX / RX | Baud, BRR | Stock transfer |
| --- | --- | --- | --- |
| USART1 | PA9 / PA10 | 115200, `0x1E6` | MIIO, DMA TX and RX |
| USART2 | PA2 / PA3 | 115200, `0xF3` | Blocking console output |
| USART6 | PA11 / PA12 | 9600, `0x16C9` | Particle sensor, DMA RX |

The [Rust board](../../../mcu/boards/purifier/ac_m6_b01.rs) uses interrupt-buffered
USART1 and USART6. The USART2 console above describes stock firmware.
The board declaration does not assign that port to the candidate. The [particle sensor](../../drivers/sensors/particles.md) has two control
outputs. A one-second low pulse on PA15 restored the `0x43` frame stream
on the bench. The original toggles PA15 and drives PC10 high. The header labels
include `SET`. Which of the two lines reaches that contact, and which is a
board-level power or standby control, is unknown.

### 4.3 I2C and SPI

All I²C addresses are seven-bit values.

| Bus | Pins | Rate | Devices |
| --- | --- | --- | --- |
| I2C1 | PB6 SCL, PB7 SDA | 100 kHz | FT24C64A EEPROM `0x50`, SHT3x-compatible temperature and humidity `0x44`, filter RFID `0x28` |
| I2C3 | PA8 SCL, PC9 SDA | 100 kHz | Touch controller `0x10`, status register `0x15` |
| SPI2 | PB13 SCK, PB15 MOSI | 7 MHz in stock firmware | SSD1327-compatible OLED, TX only, mode 0, 8 bits, software CS |

- The [SSD1327 timing contract](../../drivers/displays/oled.md#board-connections)
  gives a 3.5 MHz SPI2 clock in this build. The [clock plan](../../architecture/clock-tree.md)
  keeps M = 8, N = 56 and P = 2, and sets the unused Q and R outputs to
  dividers 3 and 2 (`PLLCFGR = 0x23400E08`). The table above records
  the original OEM value.
- The [shared I2C1 bus](../../../mcu/apps/purifier/src/runtime/shared_bus.rs) serves the
  [EEPROM](../../drivers/storage/eeprom.md), [climate sensor](../../drivers/sensors/climate.md)
  and [RFID reader](../../drivers/storage/rfid.md). The bench reader acknowledged `0x28` with
  PB8 low and returned Version `0x18`, consistent with the CLRC663 family.
  The stock reset sequence holds PB8 high for 10 ms and then low for 10 ms.
- The [touch task](../../../mcu/apps/purifier/src/ui/keys/touch.rs) uses the dedicated bus.
- The [OLED](../../drivers/displays/oled.md) uses PB14 **low for commands**
  and **high for data**. Stock asserts PB12 and pulses PC6. The
  [display task](../../../mcu/apps/purifier/src/ui/display.rs) sends each command
  and data block through the [SPI2 DMA driver](../../../mcu/boards/purifier-boards/src/drivers/oled.rs)
  on DMA1 stream 4. A full 128 × 96 frame carries 6,144 pixel bytes.

### 4.4 DMA

v17 uses byte transfers, memory increment and normal mode. The table
describes the stock requests. Rust uses the transfers described in §4.2–4.3.

| Stream | Channel | Direction | Request | IRQ | Control |
| --- | --- | --- | --- | --- | --- |
| DMA1 stream 4 | 0 | Memory → peripheral | SPI2_TX | 15 | `0x440` |
| DMA2 stream 1 | 5 | Peripheral → memory | USART6_RX | 57 | `0x0A000400` |
| DMA2 stream 2 | 4 | Peripheral → memory | USART1_RX | 58 | `0x08000400` |
| DMA2 stream 7 | 4 | Memory → peripheral | USART1_TX | 70 | `0x08000440` |

### 4.5 EXTI and NVIC

v17 unmasks PA0 on EXTI0 (IRQ 6) and PC7 on EXTI7 (IRQ 23), both rising.
PC7 serves the touch controller. The other four enabled external interrupts
are those of the DMA streams above. The [rear button](../../drivers/inputs/buttons.md) uses
PC12. Its active-low polarity is inferred. Rust polls it every 10 ms with
30 ms debounce. Rust adds EXTI4 for the door.

## 5. Fan and filter door

- **PA1 command.** Stock truncates RPM / 4 to whole hertz. It
  accepts 0–3200 Hz, applies nominal 50% duty and stops the channel at zero.
  For example, 390 RPM requests 97 Hz. The [Rust driver](../../../mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs)
  retains this frequency convention and uses the full 32-bit TIM5 counter.
- **PA0 feedback.** IRQ 6 counts the edges. Every ten 500 ms intervals v17
  multiplies the count by 4/5. Thus 1125 edges in five seconds give 900 RPM.
  This scale implies 15 counted edges per revolution. The bench
  observation of about 97 edges/s at 97 Hz corroborates the signal ratio.
  It does not independently count rotor revolutions.
- **PC2 auxiliary.** Stock raises PC2 when it drives the motor
  and in some of the ways it stops it. The fan
  connector and the unique auxiliary GPIO support the `BRK` inference.
  The electrical polarity and braking action remain unresolved. The Rust
  firmware leaves PC2 unconfigured.
- **PB4 contact.** In v17 high = open, for the door handling and
  for the diagnostic output alike. The connector suggests a switch
  to ground. There is no internal pull. The external bias and unplugged
  level are electrical properties. Rust [enables the rising edge](../../../mcu/boards/purifier-boards/src/init.rs)
  to stop the fan on opening. The [supervisor](../../apps/purifier/motor-supervision.md) checks
  the live level to detect closure.
- **Timer gate.** Rust routes TIM4 TRGO to TIM5 ITR2. A 5 ms compare wakes
  the supervisor. Expiry of the 20 ms one-pulse [deadline](../../apps/purifier/motor-deadlines.md)
  stops TIM4 and gates TIM5 even when software cannot service the interrupt.
  This route is specific to the [3H timer pair](../../drivers/motors/contacts-and-feedback.md).

## 6. Bootloader and application

The [stock loader](../../firmware/bootloaders.md) uses USART1 for the XMODEM transfer
and USART2 for diagnostics. Both remain at 115200 8N1. The loader configures
PB4 as input, EXTI0 and EXTI7 as above, PB12/PB14 high and PA15/PC2/PC6/PC10
low. It leaves IWDG startup to the application. The Rust [handoff](../../firmware/handoff.md)
handles inherited state.

## 7. Connector cross-check

| Board marking | Inferred MCU connection |
| --- | --- |
| Fan `24v GND 5v PWM BRK FG` | PA1 clock, PC2 auxiliary, PA0 feedback. See §5 for the `BRK` interpretation |
| `BOT_DOOR GND` | PB4, switch to ground |
| PM `RX TX SET GND 5V` | USART6, PA15 and PC10 controls as described in §4.2 |
| `SDA 3.3v STATE GND SCL` | Climate sensor on I2C1. No separate `STATE` GPIO user identified |
| `SCL GND LED_ON 3.3V SDA` | Compatible with I2C1. The label alone cannot assign PB9 to `LED_ON` |
| J6 `SCL SDA INT RESET SDIN D/C S_SCL CS RED ORG GRN` | PA8, PC9, PC7, PC6, PB15, PB14, PB13, PB12, PB0, PA7, PA6 respectively |
| J9 | PA13 SWDIO, PA14 SWCLK, PB3 SWO |

## Particle UART evidence

The original 0017 used the 0x59 opcode with values 1, 0, 1 and 1
at startup, Sleep, Auto and On in a simulated H44 exchange. Its physical
effect is unknown. The [driver](../../drivers/sensors/particles.md#recovery-and-sleep) first
tries UART Wake after a Cubic exchange. Without a subsequent valid frame,
PA15 is held low for at least 1 s. The deadline covers the partial first
millisecond. PC10 remains high. E4 recovery on the actual PM2008MZ after
the first identity request has yet to be demonstrated.
