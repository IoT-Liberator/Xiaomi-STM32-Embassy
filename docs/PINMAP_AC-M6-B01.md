# Xiaomi Mi Air Purifier 3H pin map (AC-M6-B01)

[Documentation](README.md) · [Board comparison](PURIFIER_PROFILES.md) · [Elite](PINMAP_MEB1.md) · [4](PINMAP_MB5.md) · [4 Pro](PINMAP_VB4.md) · [Smartmi](PINMAP_ZA1.md)

## 1. Scope and evidence

**All 29 GPIO assignments are confirmed by inference from firmware 0017**
for `zhimi.airpurifier.mb3`. The board uses an STM32F412RET6 in LQFP64.
The [3H hardware reference](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/HARDWARE_EVIDENCE_3H.md)
identifies the device and connector labels. Bench observations also establish
the three LED colors, the RFID reset behavior, particle sensor traffic and the
relationship between the fan command and feedback at one speed.

The v17 application starts at `0x0800C200` after the slot header at `0x0800C000`.
A reset trace through the first SVC (`0x0802738E`) covers all 19 call sites of
the GPIO initializer (`0x08025D48`). The stock init column gives the address
of each call in flash. Multiple pins can share one call. The other mode
writer is the deinitializer at `0x08025F22`. Runtime users of the high, low
and read helpers (`0x0802097C`, `0x080209A4` and `0x080209D2`) and the
peripheral handles identify the signal paths.

Pin assignments and electrical properties have different evidence. In
references to individual claims, [C] means confirmed by inference or
observation, [V] marks a proposed electrical interpretation and [?] marks
an unknown load. For example, PC2 is a confirmed motor GPIO. Its exact
electrical action is still uncertain. A GPIO name identifies an MCU pad.
The connector order and any external pulls require separate evidence.

## 2. Clock tree and system

| Resource | v17 setting | Evidence |
| --- | --- | --- |
| Source and PLL | HSE, M = 8, N = 56, P = 2, Q = 2 | PLLCFGR `0x22400E08` at `0x0802811E` |
| Clocks | HSE 16 MHz inferred, SYSCLK and AHB 56 MHz, APB1 28 MHz, APB2 and timers 56 MHz | CFGR `0x100A`, AHB /1, APB1 /2, APB2 /1 |
| Flash | One wait state, prefetch and instruction/data caches | ACR `0x701` |
| Vectors | VTOR `0x0800C200` | `0x08035BDA` |
| Watchdog | IWDG /32, reload `0xFFF`, about 4.1 s at nominal LSI | `0x0802846E–0x080284A6`, `0x080359F8` |
| RTC | LSI, LSE unused | BDCR `0x8200` and CSR LSION |
| Tick | SysTick 1 kHz | Reload 55999 at `0x080234A0` |
| Enabled clocks | GPIOA/B/C/H, DMA1/2, timers and buses in §4, PWR, SYSCFG | AHB1ENR `0x00600087`, APB1ENR `0x10A2418A`, APB2ENR `0x4032` |

The external frequency follows from the PLL ratio, the SysTick reload,
three UART divisors (§4.2) and the 7 MHz PWM calculation at `0x0801405A`.
These agree on the frequency assumed by the firmware. The
[Rust clock tree](../mcu/boards/purifier-boards/src/clocks/crystal.rs) uses that value.

## 3. Pin table (LQFP64, pin-name order)

Direction is relative to the MCU. PP means push-pull and OD means open-drain.
The table reports the stock GPIO mode. All outputs use the low speed setting.
A missing pull means the internal pull is disabled. SCL is driven by the
master with the line readable for clock stretching.

| Pin | Direction | GPIO mode | Signal | Role | Stock init |
| --- | --- | --- | --- | --- | --- |
| PA0 | In | Input | `EXTI0` | Fan feedback (FG), rising edge, IRQ 6 [C] | `0x080228F0` |
| PA1 | Out | AF2 PP | `TIM5_CH2` | Fan command, variable frequency, active high [C] | `0x0802778A` |
| PA2 | Out | AF7 PP, pull-up | `USART2_TX` | Diagnostic log, connector unknown | `0x0802794E` |
| PA3 | In | AF7 PP, pull-up | `USART2_RX` | Diagnostic RX mux, no consumer identified | `0x0802794E` |
| PA6 | Out | AF9 PP | `TIM13_CH1` | Green air-quality LED, bench observation | `0x080277E0` |
| PA7 | Out | AF9 PP | `TIM14_CH1` | Orange air-quality LED, bench observation | `0x08027808` |
| PA8 | I/O | AF4 OD, pull-up | `I2C3_SCL` | Touch controller clock | `0x080274DE` |
| PA9 | Out | AF7 PP, pull-up | `USART1_TX` | MIIO to ESP32 IO16, also loader TX | `0x08027854` |
| PA10 | In | AF7 PP, pull-up | `USART1_RX` | MIIO from ESP32 IO17, also loader RX | `0x08027854` |
| PA11 | Out | AF8 PP, pull-up | `USART6_TX` | Particle sensor commands, including H43 identification | `0x08027992` |
| PA12 | In | AF8 PP, pull-up | `USART6_RX` | Particle sensor frames | `0x08027992` |
| PA15 | Out | GPIO PP | `GPIO` | Particle sensor control, high at startup, low pulse restores H43 streaming | `0x08022938` |
| PB0 | Out | AF2 PP | `TIM3_CH3` | Red air-quality LED, bench observation | `0x08027760` |
| PB4 | In | Input | `GPIO` | Filter door, high = open [C], Rust also uses EXTI4 | `0x08022962` |
| PB6 | I/O | AF4 OD, pull-up | `I2C1_SCL` | EEPROM, temperature/humidity and RFID clock | `0x08027470` |
| PB7 | I/O | AF4 OD, pull-up | `I2C1_SDA` | EEPROM, temperature/humidity and RFID data | `0x08027470` |
| PB8 | Out | GPIO PP | `GPIO` | RFID reset, high at startup, held low for operation | `0x0802290A` |
| PB9 | Out | GPIO PP | `GPIO` | High at startup, downstream load unknown [?] | `0x0802290A` |
| PB12 | Out | GPIO PP | `GPIO` | OLED chip select, active low | `0x0802290A` |
| PB13 | Out | AF5 PP, pull-up | `SPI2_SCK` | OLED serial clock | `0x080275C8` |
| PB14 | Out | GPIO PP | `GPIO` | OLED D/C, low for commands and high for data | `0x0802290A` |
| PB15 | Out | AF5 PP, pull-up | `SPI2_MOSI` | OLED commands and pixels | `0x080275C8` |
| PC2 | Out | GPIO PP | `GPIO` | Fan auxiliary output, initially low. Candidate `BRK` [V], see §5 | `0x080228DC` |
| PC6 | Out | GPIO PP | `GPIO` | OLED reset, initially low, released high | `0x080228DC` |
| PC7 | In | Input | `EXTI7` | Touch interrupt, rising edge, IRQ 23 | `0x0802291E` |
| PC8 | Out | AF3 PP | `TIM8_CH3` | Buzzer, PWM mode 1, nominal 50% duty [C] | `0x080277B6` |
| PC9 | I/O | AF4 OD, pull-up | `I2C3_SDA` | Touch controller data | `0x080274BE` |
| PC10 | Out | GPIO PP | `GPIO` | Second particle sensor control, high at startup | `0x080228DC` |
| PC12 | In | Input | `GPIO` | Rear button, polled [C], active low inferred [V] | `0x0802294E` |

Additional package connections outside the 29 configured GPIOs follow.

| Pins | Function |
| --- | --- |
| PA13, PA14 | SWDIO and SWCLK on J9, left at reset configuration |
| PB3 | JTDO/SWO, J9 carries SWO, unused by v17 |
| PH0, PH1 | OSC_IN and OSC_OUT for HSE |
| PA4, PA5, PB1, PB2, PB5, PB10, PC0, PC1, PC3–PC5, PC11, PC13–PC15, PD2 | No application GPIO setup. PB2 also serves as BOOT1. PC14/PC15 are free of LSE use |
| NRST, BOOT0, VBAT, VCAP, supply and ground pins | Dedicated package functions outside the GPIO trace |

## 4. Peripherals

### 4.1 Timers

| Timer | Pin | Stock use | Handle in RAM | Code reference |
| --- | --- | --- | --- | --- |
| TIM5_CH2 | PA1 | Fan clock | `0x2003505C` | Setup `0x0802244E`, drive `0x0801AE42` |
| TIM8_CH3 | PC8 | Buzzer | `0x20035098` | Setup `0x080224EE`, start and stop `0x0802072A–0x0802077C` |
| TIM13_CH1 | PA6 | Green, index 0 | `0x200350D4` | `0x0800C67C` |
| TIM14_CH1 | PA7 | Orange, index 1 | `0x20035110` | `0x0800C68C` |
| TIM3_CH3 | PB0 | Red, index 2 | `0x20035020` | `0x0800C698` |

The stock PWM mode 1 helper at `0x08014044` uses a 7 MHz counter.
It sets `ARR = floor(7000000 / Hz) − 1` and `CCR = floor(ARR × duty / 100)`.
The [LED driver](../mcu/boards/purifier-boards/src/drivers/lights/mod.rs) uses the three
observed colors. The [buzzer](DRIVER_BUZZER.md) has its own channel.
Rust assigns the Embassy time driver to TIM2 and the supervisor to TIM4.

### 4.2 UARTs

All three use 8N1 with no hardware flow control. TX and RX are named from
the STM32 side. The ESP32 receives on IO16 and transmits on IO17.

| Port | Pins TX / RX | Baud, BRR | Stock transfer | Evidence |
| --- | --- | --- | --- | --- |
| USART1 | PA9 / PA10 | 115200, `0x1E6` | MIIO, DMA TX and RX | Setup `0x080226FA`, MIIO `0x08019B2C–0x0801A1B0` |
| USART2 | PA2 / PA3 | 115200, `0xF3` | Blocking console output | Setup `0x08022744`, log path `0x080163BE` and `0x080291E8` |
| USART6 | PA11 / PA12 | 9600, `0x16C9` | Particle sensor, DMA RX | Setup `0x0802278E`, PM `0x0801EFB2–0x0801FFF0` |

The [Rust board](../mcu/boards/purifier-boards/src/board/mb3.rs) uses interrupt-buffered
USART1 and USART6. The [particle sensor](DRIVER_PMS.md) has two control
outputs. A one-second low pulse on PA15 restored the `0x43` frame stream
on the bench. The stock PM routine toggles PA15 at `0x08020070–0x0802007E`
and writes PC10 high at `0x080200CC` and `0x0802018A`. The header labels
include `SET`. The firmware alone cannot distinguish the header contact
from a board-level power or standby control.

### 4.3 I2C and SPI

All I²C addresses are seven-bit values.

| Bus | Pins | Rate | Devices | Setup / RAM handle |
| --- | --- | --- | --- | --- |
| I2C1 | PB6 SCL, PB7 SDA | 100 kHz | FT24C64A EEPROM `0x50`, SHT3x-compatible temperature and humidity `0x44`, filter RFID `0x28` | `0x0802215C` / `0x20034E38` |
| I2C3 | PA8 SCL, PC9 SDA | 100 kHz | Touch controller `0x10`, status register `0x15` | `0x080221C4` / `0x20034E8C` |
| SPI2 | PB13 SCK, PB15 MOSI | 7 MHz | SSD1327-compatible OLED, TX only, mode 0, 8 bits, software CS | `0x08022328` / `0x20034DE0` |

- The [shared I2C1 bus](../mcu/apps/purifier/src/runtime/shared_bus.rs) serves the
  [EEPROM](DRIVER_EEPROM.md) (`0x08023648`), [climate sensor](DRIVER_TH.md)
  (`0x08020370–0x0802045E`) and [RFID reader](DRIVER_RFID.md)
  (`0x0801B1EC–0x0801B452`). The bench reader acknowledged `0x28` with
  PB8 low and returned Version `0x18`, consistent with the CLRC663 family.
  The stock reset sequence holds PB8 high for 10 ms and then low for 10 ms
  (`0x0801B8AE–0x0801B8BC`).
- The [touch task](../mcu/apps/purifier/src/ui/touch.rs) uses the dedicated bus.
  The stock accessors are `0x08020BA4` and `0x08020BE8`.
- The [OLED](DRIVER_OLED.md) uses PB14 **low for commands** (`0x0801C5EC`)
  and **high for data** (`0x0801C66C`). The window and pixel sequence at
  `0x0801C68A` distinguishes the two paths. Stock asserts PB12 at
  `0x0801E50E` and pulses PC6 at `0x0801E526–0x0801E53C`. The
  [Rust OLED task](../mcu/apps/purifier/src/ui/display.rs) selects the panel for
  each blocking transfer. Each 128 × 96 frame carries 6144 pixel bytes.

### 4.4 DMA

v17 uses byte transfers, memory increment and normal mode. The table
describes the stock requests. Rust uses the transfers described in §4.2–4.3.

| Stream | Channel | Direction | Request | IRQ | Handler | Control |
| --- | --- | --- | --- | --- | --- | --- |
| DMA1 stream 4 | 0 | Memory → peripheral | SPI2_TX | 15 | `0x08035AB7` | `0x440` |
| DMA2 stream 1 | 5 | Peripheral → memory | USART6_RX | 57 | `0x08035ADB` | `0x0A000400` |
| DMA2 stream 2 | 4 | Peripheral → memory | USART1_RX | 58 | `0x08035AE5` | `0x08000400` |
| DMA2 stream 7 | 4 | Memory → peripheral | USART1_TX | 70 | `0x08035AEF` | `0x08000440` |

### 4.5 EXTI and NVIC

v17 unmasks PA0 on EXTI0 (IRQ 6) and PC7 on EXTI7 (IRQ 23), both rising.
The PC7 handler at `0x08035AC0` calls the touch routine at `0x08020B5C`.
The other four enabled external interrupts are the DMA handlers above.
The [rear button](DRIVER_BUTTON.md) uses PC12. Its active-low interpretation
follows the state machine at `0x0800E214`. Rust polls it every 10 ms with
30 ms debounce. Rust adds EXTI4 for the door.

## 5. Fan and filter door

- **PA1 command.** The stock speed paths at `0x0800CD22`, `0x0800CD64` and
  `0x0800CD9A` truncate RPM / 4 to whole hertz. The routine at `0x0801AE42`
  accepts 0–3200 Hz, applies nominal 50% duty and stops the channel at zero.
  For example, 390 RPM requests 97 Hz. The [Rust driver](../mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs)
  retains this frequency convention and uses the full 32-bit TIM5 counter.
- **PA0 feedback.** IRQ 6 (`0x08035A9C`) increments `0x20035340` via
  `0x0801AF0A`. Every ten 500 ms intervals v17 multiplies the count by 4/5
  (`0x0800CC44–0x0800CC5E`). Thus 1125 edges in five seconds give 900 RPM.
  The firmware scale implies 15 counted edges per revolution. The bench
  observation of about 97 edges/s at 97 Hz corroborates the signal ratio.
  It does not independently count rotor revolutions.
- **PC2 auxiliary.** The stock motor routine raises PC2 at `0x0801AF48`
  and in selected stop paths at `0x0801AE3C` and `0x0801AEFC`. The fan
  connector and the unique auxiliary GPIO support the `BRK` inference.
  The electrical polarity and braking action remain unresolved. The Rust
  firmware leaves PC2 unconfigured.
- **PB4 contact.** The v17 door handler (`0x0800E19C`) and diagnostic
  (`0x0800E8CA`) agree on high = open. The connector suggests a switch
  to ground. There is no internal pull. The external bias and unplugged
  level are electrical properties. Rust monitors both edges and samples
  the level in the [supervisor](SUPERVISOR.md).
- **Timer gate.** Rust routes TIM4 TRGO to TIM5 ITR2. A 5 ms compare wakes
  the supervisor. Expiry of the 20 ms one-pulse [deadline](SUPERVISOR_DEADLINE.md)
  stops TIM4 and gates TIM5 even when software cannot service the interrupt.
  This route is specific to the [3H timer pair](DRIVERS_DOOR_FAN.md).

## 6. Bootloader and application

The [stock loader](STOCK_BOOTLOADER.md) uses USART1 for the XMODEM transfer
and USART2 for diagnostics. Both remain at 115200 8N1. The loader configures
PB4 as input, EXTI0 and EXTI7 as above, PB12/PB14 high and PA15/PC2/PC6/PC10
low (`0x080035E6` and `0x080035EE`). The captured path leaves IWDG startup
to the application. The Rust [handoff](HANDOFF.md) handles inherited state.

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
