# Pin map: AC-M6-B01 mainboard (STM32F412RET6) as configured by stock firmware v17

Status: **WP-0.3 deliverable, 2026-11-12. Derived by static analysis and emulation only. No hardware was probed.**
Nothing here is electrically confirmed unless a board photo says so ([HARDWARE_EVIDENCE_3H.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/HARDWARE_EVIDENCE_3H.md)).
Driver work packages (WP-2.x) may rely on a row only as far as its tag allows (§5).

## 1. Scope, method, limits

Subject: the owner's verified v17 image (flash base `0x08000000`, bootloader `0x08000000–0x08005FFF`, application slot header at
`0x0800C000`, vector table at `0x0800C200`). The image and all intermediate artefacts are private and are not in this repository;
this document contains only our conclusions. All addresses below are v17 flash addresses unless marked RAM.

Two methods were used and are referred to as **(T)** and **(S)**:

- **(T) init trace.** The application was run in an emulator (Unicorn) from its reset vector until the RTOS scheduler starts (first
  SVC, `0x0802738E`), with every peripheral register access logged. Model: clock-ready flags follow their enable bits, a synthetic HAL
  tick, bit-band writes folded into the target register, unwritten registers read as zero (GPIOA/GPIOB start from their reset values).
- **(S) static reading** of a Thumb-2 disassembly with literal pools resolved and log strings attached to the code that references
  them. v17 logs with module-prefixed strings (`MOTOR_…`, `OLED_…`, `RFID_…`, `Touch_…`, `POWDER_Sensor_…`, `PUBLIC_Beep_…`,
  `Filter_Door:…`), which is what ties a peripheral handle to a board function.

Why the pin list is believed complete: the vendor HAL GPIO-init routine is at `0x08025D48`; it has exactly 19 call sites, and all 19
execute in (T). No direct GPIO mode-register access exists outside that routine and its de-init counterpart (`0x08025F22`, called only
from peripheral de-init code). Run-time pin access goes through three wrappers: set high `0x0802097C`, set low `0x080209A4`, read
`0x080209D2`.

"Used only by module X" statements rest on a search of the whole application for literal references to the peripheral's handle
address; indirect access through a copied pointer would not be seen.

Limits: (T) and (S) of the *same* init call count as one source. Roles come from firmware behaviour, not from copper. The emulation
ends at scheduler start; everything after that is (S) only. Timer frequencies are set at run time and were not all enumerated.

**Tags.** `[C]` two independent agreeing sources (different code paths, or firmware + board photo). `[V]` one source or an inferred
role: verify (continuity/scope) before relying on it. `[?]` configured or driven, role unknown.

## 2. Clock tree and system

| Item | Value | Tag | Evidence |
|---|---|---|---|
| Oscillator | HSE on, PLL on, SYSCLK = PLL | [C] | (T) RCC_CR/CFGR; (S) writes at `0x08027E0C`, `0x0802811E`, `0x080281F4` |
| PLL factors | source HSE, M = 8, N = 56, P = 2, Q = 2 (PLLCFGR `0x22400E08`) | [C] | (T) + (S) `0x0802811E` |
| Bus prescalers | AHB /1, APB1 /2, APB2 /1 (CFGR `0x100A`) | [C] | (T) + (S) |
| HSE crystal | **16 MHz inferred** → SYSCLK 56 MHz, PCLK1 28 MHz, PCLK2 56 MHz, timer clocks 56 MHz | [V] | Not readable from registers. Four independent constants agree with 16 MHz: SysTick reload 55999 for 1 kHz (`0x080234A0`); USART1 BRR `0x1E6` and USART2 BRR `0xF3` for a requested 115200 (`0x08022700`, `0x0802274A`); USART6 BRR `0x16C9` for 9600 (`0x08022794`); the PWM helper derives a 7 MHz timer tick from the core clock (`0x0801405A`). This proves what the firmware *assumes*; read the crystal marking to close it. |
| Flash | 1 wait state, prefetch + I/D cache (ACR `0x701`) | [C] | (T) + (S) `0x08027A70…0x080281CE` |
| Vector table | VTOR = `0x0800C200` | [C] | (T) + (S) `0x08035BDA` |
| Watchdog | IWDG started during init: prescaler /32, reload `0xFFF` (≈ 4.1 s at nominal LSI) | [C] | (T) + (S) `0x0802846E…0x080284A6`; second user at `0x080359F8` |
| RTC | enabled, clocked from LSI; LSE is not used | [V] | (T) BDCR `0x8200`, CSR LSION |
| Tick / RTOS | SysTick 1 kHz; RTOS with named tasks and software timers | [C] | (T) SysTick registers; (S) task/timer name strings |
| Clocks enabled | GPIOA/B/C/H, DMA1, DMA2; TIM3, TIM5, TIM13, TIM14, SPI2, USART2, I2C1, I2C3, PWR; TIM8, USART1, USART6, SYSCFG | [C] | (T) AHB1ENR `0x00600087`, APB1ENR `0x10A2418A`, APB2ENR `0x4032` |

No ADC, no USB, no SDIO, no CAN, no LSE, no other timers are enabled by v17.

## 3. Pin table (LQFP64, pin-name order)

"Init" is the address of the call into the GPIO-init routine. All configured pins use the lowest speed setting. Pins not listed in
the trace are in reset state (analog-free floating input), written as "not configured".

| Pin | Configuration | Signal | Board function | Tag | Evidence |
|---|---|---|---|---|---|
| PA0 | input, EXTI0 rising edge, no pull | EXTI0 | Fan tachometer (FG) | [C] | Init `0x080228F0`, NVIC IRQ 6 enabled `0x080229AC`; ISR `0x08035A9C` calls the MOTOR-module pulse counter `0x0801AF0A` (RAM `0x20035340`). Photo: fan connector has an `FG` pin. |
| PA1 | AF2 push-pull, no pull | TIM5_CH2 | Fan speed command: variable-frequency clock, 50 % duty | [C] | Init `0x0802778A` (+ TIM5 handle set-up `0x0802244E`); run time: `MOTOR_Set` `0x0801AE42` drives the same handle/channel through the PWM helper. See §5. |
| PA2 | AF7 push-pull, pull-up | USART2_TX | Debug/log console TX | [V] | Init `0x0802794E`; handle used only by the debug-print path (`0x080163BE`, `0x080291E8`). Destination connector unknown. |
| PA3 | AF7 push-pull, pull-up | USART2_RX | Debug console RX | [V] | same |
| PA4, PA5 | not configured | – | – | – | – |
| PA6 | AF9 push-pull | TIM13_CH1 | Panel LED PWM (one of RED/ORG/GRN) | [C] pin is an LED PWM; [V] which colour | Init `0x080277E0`; PWM helper `0x0800C670` (shared by TIM3/TIM13/TIM14, called from display and power-indicator code). Photo: J6 carries `RED ORG GRN`. Green (seen on the bench 2026-12-04, clean air). v17 LED index 0 (`0x0800C670`: TIM13, TIM14, TIM3 CH3 in that order; 7 MHz counter, 10 kHz, duty in percent). Driven by `board_3h::aqi_led`. |
| PA7 | AF9 push-pull | TIM14_CH1 | Panel LED PWM (one of RED/ORG/GRN) | as PA6 | Init `0x08027808`; same helper Orange (seen on the bench 2026-12-04, user observation). v17 LED index 1 (`0x0800C670`: TIM13, TIM14, TIM3 CH3 in that order; 7 MHz counter, 10 kHz, duty in percent). Driven by `board_3h::aqi_led`. |
| PA8 | AF4 open-drain, pull-up | I2C3_SCL | Touch controller bus | [C] | Init `0x080274DE`; I2C3 handle used only by the Touch module (`0x08020BA4`, `0x08020BE8`). Photo: J6 `SCL SDA INT`. |
| PA9 | AF7 push-pull, pull-up | USART1_TX | MIIO link, STM32 → ESP32 | [C] signal; [V] routing | Init `0x08027854`; USART1 handle used only by the MIIO module (`0x08019B2C…0x0801A1B0`). |
| PA10 | AF7 push-pull, pull-up | USART1_RX | MIIO link, ESP32 → STM32 | [C] signal; [V] routing | same |
| PA11 | AF8 push-pull, pull-up | USART6_TX | PM sensor UART TX | [C] | Init `0x08027992`; USART6 handle used only by the `POWDER_Sensor` module (`0x0801EFB2…0x0801FFF0`). Photo: PM header `RX TX SET`. |
| PA12 | AF8 push-pull, pull-up | USART6_RX | PM sensor UART RX | [C] | same |
| PA13, PA14 | reset state | SWDIO, SWCLK | SWD (J9) | [C] | Never reconfigured; photo J9 |
| PA15 | output push-pull, high after init | GPIO | PM sensor control line (SET or power); a 1 s low pulse returns the header-0x43 sensor to its frame stream (bench 2026-12-04) | [V] | Init `0x08022938`; driven only by the PM module: low `0x08020070`, high `0x0802007E`, high `0x080200C2` |
| PB0 | AF2 push-pull | TIM3_CH3 | Panel LED PWM (one of RED/ORG/GRN) | as PA6 | Init `0x08027760`; same helper. Red (seen on the bench 2026-12-04 at high PM, user observation). v17 LED index 2 (`0x0800C670`: TIM13, TIM14, TIM3 CH3 in that order; 7 MHz counter, 10 kHz, duty in percent). Driven by `board_3h::aqi_led`. |
| PB1, PB2 | not configured | – (PB2 = BOOT1) | – | – | – |
| PB3 | reset state | (JTDO/SWO) | SWO on J9 per photo | [V] | Never reconfigured; v17 does not use SWO |
| PB4 | input, no pull, polled | GPIO | Filter-door switch; firmware reads 1 = open | [C] pin and firmware polarity; [V] electrical | Init `0x08022962`; readers `0x0800E19C` and `0x0800E8CA`. See §5. |
| PB5 | not configured | – | – | – | – |
| PB6 | AF4 open-drain, pull-up | I2C1_SCL | Shared bus: EEPROM, T/RH sensor, RFID reader | [C] | Init `0x08027470`; users in §4.3 |
| PB7 | AF4 open-drain, pull-up | I2C1_SDA | same | [C] | same |
| PB8 | output push-pull, high after init | GPIO | RFID reader reset; the reader answers only while it is low | [C] bench 2026-12-04 | Init `0x0802290A`; pulsed only inside the RFID module (`0x0801B8AE`, `0x0801B8BC`: high, 10 ms, low, 10 ms). Bus scan: no 0x28 with PB8 high, 0x28 present after the pulse. [DRIVER_RFID.md](DRIVER_RFID.md) |
| PB9 | output push-pull, high after init | GPIO | unknown; never written again | [?] | Init `0x0802290A`. Candidates: `LED_ON` on the 5-pin panel header, or a supply enable. |
| PB10 | not configured | – | – | – | – |
| PB12 | output push-pull, high after init | GPIO | OLED chip select (held low from `OLED_Init`) | [V] | Init `0x0802290A`; low at `0x0801E50E`, no later writer. Photo: J6 `CS`. |
| PB13 | AF5 push-pull, pull-up | SPI2_SCK | OLED clock | [C] | Init `0x080275C8`; SPI2 handle used only by the OLED module (`0x0801C620`, `0x0801C67E`); owner's earlier OLED analysis; photo J6 `S_SCL` |
| PB14 | output push-pull, high after init | GPIO | OLED control line toggled per SPI transfer; D/C per photo | [C] OLED control pin; [V] D/C role and polarity | Init `0x0802290A`; written before each SPI transfer in the OLED data path (`0x0801C5EC`, level 0) and command path (`0x0801C66C`, level 1). The levels are the reverse of the usual D/C convention: recheck before use. Photo J6 `D/C`. |
| PB15 | AF5 push-pull, pull-up | SPI2_MOSI | OLED data | [C] | as PB13; photo J6 `SDIN` |
| PC0, PC1 | not configured | – | – | – | – |
| PC2 | output push-pull, low after init | GPIO | Fan-driver control line, candidate `BRK` | [V] | Init `0x080228DC`; set high by `MOTOR_Clk_Init` (`0x0801AF48`) and, conditionally on the motor state, in MOTOR stop paths (`0x0801AE3C`, `0x0801AEFC`). No code drives it low after init. See §5. |
| PC3, PC4, PC5 | not configured | – | – | – | – |
| PC6 | output push-pull, low after init | GPIO | OLED (panel) reset | [C] | Init `0x080228DC`; low then high inside `OLED_Init` (`0x0801E526`, `0x0801E53C`). Photo J6 `RESET`. |
| PC7 | input, EXTI7 rising edge, no pull | EXTI7 | Touch controller interrupt | [C] | Init `0x0802291E`, EXTICR routes line 7 to port C, NVIC IRQ 23 enabled `0x080229BC`; ISR `0x08035AC0` calls `0x08020B5C` in the Touch module. Photo J6 `INT`. |
| PC8 | AF3 push-pull | TIM8_CH3 | Buzzer | [C] | Init `0x080277B6`; Beep module starts/stops TIM8 channel 3 at 50 % duty (`0x0802072A…0x08020744`, `0x0802077C`) |
| PC9 | AF4 open-drain, pull-up | I2C3_SDA | Touch controller bus | [C] | Init `0x080274BE`; as PA8 |
| PC10 | output push-pull, high after init | GPIO | PM sensor control line (SET or RESET/power) | [V] | Init `0x080228DC`; driven only by the PM module (`0x080200CC`, `0x0802018A`, both high) |
| PC11 | not configured | – | – | – | – |
| PC12 | input, no pull, polled | GPIO | Push button (active level 0 inferred from the branches) | [C] pin; [V] which button and polarity | Init `0x0802294E`; button state machine `0x0800E214`; sampled up to 25 times at 200 ms during start-up (`0x0801148C…0x080114AA`) |
| PC13 | not configured | – | – | – | – |
| PC14, PC15 | not configured | (OSC32) | LSE not used by v17 | [V] | RTC runs from LSI |
| PD2 | not configured | – | – | – | – |
| PH0, PH1 | oscillator | OSC_IN/OSC_OUT | HSE crystal | [C] | HSE enabled and used as PLL source |
| NRST, BOOT0, VBAT, VCAP_1, VDD/VSS/VDDA | – | – | not visible to firmware analysis | – | – |

## 4. Peripherals

### 4.1 Timers

| Timer | Channel / pin | Mode | Role | Tag | Evidence |
|---|---|---|---|---|---|
| TIM5 (32-bit, APB1) | CH2 / PA1 | PWM mode 1, preload | Fan clock output | [C] | handle RAM `0x2003505C`, set-up `0x0802244E`; users `0x0801ADD2`, `0x0801AEB6`, `0x0801AEE0` (all MOTOR module) |
| TIM8 (advanced, APB2) | CH3 / PC8 | PWM mode 1 | Buzzer | [C] | handle RAM `0x20035098`, set-up `0x080224EE`; users `0x0802072A`, `0x08020772` |
| TIM3 (APB1) | CH3 / PB0 | PWM mode 1 | Panel LED | [C]/[V] | handle RAM `0x20035020`; user `0x0800C698` |
| TIM13 (APB1) | CH1 / PA6 | PWM mode 1 | Panel LED | [C]/[V] | handle RAM `0x200350D4`; user `0x0800C67C` |
| TIM14 (APB1) | CH1 / PA7 | PWM mode 1 | Panel LED | [C]/[V] | handle RAM `0x20035110`; user `0x0800C68C` |

Prescaler and period are zero after init and are programmed at run time by one helper (`0x08014044`, arguments: frequency and duty in
percent): prescaler = core clock / 7 000 000 − 1, period = 7 000 000 / frequency − 1, compare = period × duty / 100; start `0x08014000`,
stop `0x08014022`. With the inferred 56 MHz core clock the timer tick is 7 MHz. No timer interrupt is used.

### 4.2 UARTs

| UART | Pins | Format | Transfer | Role | Tag | Evidence |
|---|---|---|---|---|---|---|
| USART1 | PA9 TX, PA10 RX | 115200 8N1, no flow control | DMA RX and TX | MIIO link to the ESP32 | [C] | set-up `0x080226FA`; only user is the MIIO module (command strings `get_down`, `properties_changed`, `model`, `mcu_version`); photos doc: link is 115200 8N1 on ESP IO16/IO17 |
| USART2 | PA2 TX, PA3 RX | 115200 8N1 | blocking, no DMA, no IRQ | Debug log | [V] | set-up `0x08022744`; users `0x080163BE`, `0x080291E8` |
| USART6 | PA11 TX, PA12 RX | 9600 8N1 | DMA RX | PM laser sensor | [C] | set-up `0x0802278E`; only user is the PM module |

No USART interrupt vector is populated: reception is DMA-based and polled from tasks.

### 4.3 I2C and SPI

| Bus | Pins | Speed | Devices | Tag | Evidence |
|---|---|---|---|---|---|
| I2C1 | PB6 SCL, PB7 SDA | 100 kHz | EEPROM FT24C64A at 0x50; T/RH sensor (SHT module `0x08020370…0x0802045E`); filter RFID reader (register access functions `0x0801B1EC…0x0801B452`). Access is serialised by a mutex. | [C] bus membership | set-up `0x0802215C`, handle RAM `0x20034E38` |
| I2C3 | PA8 SCL, PC9 SDA | 100 kHz | Touch controller | [C] | set-up `0x080221C4`, handle RAM `0x20034E8C` |
| SPI2 | PB13 SCK, PB15 MOSI (no MISO pin) | master, software NSS, PCLK1/4 (7 MHz inferred), mode 0, 8-bit, single-line transmit | OLED | [C] | set-up `0x08022328`, handle RAM `0x20034DE0` |

Finding: **the RFID reader is on I2C1, not on SPI.** The RFID register read/write functions use the I2C1 handle and the shared I2C
error-recovery path. The device-address arguments at the call sites (HAL convention, 7-bit address shifted left) give these 7-bit addresses: EEPROM 0x50
(`0x08023648`), RFID reader **0x28** (`0x0801B1EC`, `0x0801B264`, `0x0801B370`, `0x0801B410`). The bench unit's reader is a CLRC663-family part (Version 0x18), not an MFRC522 ([DRIVER_RFID.md](DRIVER_RFID.md)), T/RH sensor
**0x44** (`0x08020370…0x0802045E`; the SHT3x/SHT4x default), touch controller **0x10** on I2C3 (`0x08020BA4`, `0x08020BE8`). Tag [V]:
the convention is inferred from the EEPROM case, whose 0x50 is known independently. The `mfrc522` crate choice in SITE_PLAN §5 must
support the I2C interface.

### 4.4 DMA

| Stream | Channel | Direction | Peripheral | IRQ (handler) | Evidence |
|---|---|---|---|---|---|
| DMA1 Stream 4 | 0 | memory → peripheral | SPI2_TX | 15 (`0x08035AB7`) | (T) control word `0x440`; linked in SPI2 set-up `0x080275CC` |
| DMA2 Stream 1 | 5 | peripheral → memory | USART6_RX | 57 (`0x08035ADB`) | (T) `0x0A000400` |
| DMA2 Stream 2 | 4 | peripheral → memory | USART1_RX | 58 (`0x08035AE5`) | (T) `0x08000400` |
| DMA2 Stream 7 | 4 | memory → peripheral | USART1_TX | 70 (`0x08035AEF`) | (T) `0x08000440` |

All: byte transfers, memory increment, normal (non-circular) mode. Tag [C] for the stream/channel assignment ((T) values match the
F412 request mapping and the per-peripheral set-up code).

### 4.5 EXTI and NVIC

EXTI lines 0 and 7 are unmasked, rising edge only; line 0 is routed to port A, line 7 to port C. Interrupts enabled by v17
(`0x0802281C…0x0802284C`, `0x080229AC`, `0x080229BC`): 6 (EXTI0), 15, 23 (EXTI9_5), 57, 58, 70. These six, plus the core exceptions,
are the only vectors with real handlers; every other vector points to a default stub.

## 5. Safety-relevant signals: fan and filter door

| Signal | Claim | Source 1 | Source 2 | Tag | A driver may rely on |
|---|---|---|---|---|---|
| PA1 | Fan speed command = TIM5_CH2 output | MSP init: PA1 to AF2 (`0x0802778A`), TIM5 handle set-up (`0x0802244E`) | MOTOR module run time: `MOTOR_Set` (`0x0801AE42`) checks 0…3200 (`0x0801AE4E`), calls the PWM helper with that value as **frequency** and duty 50 (`0x0801AEC0`) on the TIM5 handle, channel 2; stop paths stop the same channel (`0x0801ADDC`, `0x0801AEEA`) | [C] | pin and timer channel. The command is a frequency (Hz, 50 % duty), not a duty cycle. Hz → RPM mapping is unknown. |
| PA0 | Fan tach input | Init: EXTI0 rising on port A (`0x080228F0`), IRQ enabled (`0x080229AC`) | ISR `0x08035A9C` → pulse counter in the MOTOR module (`0x0801AF0A`, RAM `0x20035340`); the counter is scaled (×4/5) and stored (`0x0800CC44…0x0800CC56`) into the word that the diagnostic report prints as `Motor1_Speed` (`0x0800E962`), then cleared, every ten 500 ms ticks (5 s), so the stock speed is four times the pulse rate | [C] | pin and edge. Bench 2026-12-04: about 97 pulses/s at a 97 Hz clock. Mechanical pulses per revolution unknown. |
| PC2 | Fan-driver control output | Init low (`0x080228DC`) | MOTOR module sets it high (`0x0801AF48`, `0x0801AE3C`, `0x0801AEFC`) | [V] | nothing yet. Role (brake / enable) and active level are **not** established. The photo shows a `BRK` pin on the fan connector and PC2 is the only other motor-module GPIO, so "PC2 = BRK" is the leading candidate. Missing second source: continuity PC2 ↔ `BRK`, and a scope capture across a stop. |
| PB4 | Filter-door switch, firmware level 1 = open | Init: plain input (`0x08022962`); periodic door handler `0x0800E19C` reads it and latches the door flag (RAM `0x200353FC`) | Diagnostic report `0x0800E8CA` prints `Filter_Door:open` when the pin reads 1 and `Filter_Door:close` otherwise | [C] pin, [C] firmware polarity, [V] electrical | pin and logic level as the firmware sees it. No internal pull is enabled, so an external pull-up is implied (photo: `BOT_DOOR GND`, i.e. switch to ground): confirm that a broken wire reads "open". |

Consequences for the safety invariants in SITE_PLAN §2:

- v17 has **no dedicated brake actuation in the stop path that we could identify**: stopping is done by stopping the clock on PA1.
  S1's wording "brake asserted" needs the PC2 question answered (WP-0.4 capture) or rewording.
- The door is **polled**, not interrupt-driven, in v17. Our firmware may use EXTI4 on PB4 to meet the S1 time bound; that is a design
  choice, not stock behaviour.
- A second motor slot exists in code (software timer `smartmi-clkmotor2`, empty callback `0x0801AF09`) but has no pins.

## 6. Bootloader versus application

The bootloader (same emulation method, coarse) uses the same PLL set-up and configures USART1 (PA9/PA10) and USART2 (PA2/PA3), both
115200 8N1 with pull-ups, PB4 as input and EXTI lines 0 and 7 as in the application; it drives PB12/PB14 high and PA15/PC2/PC6/PC10
low (`0x080035E6`, `0x080035EE`) and then polls. Tag [V]. Which UART carries the XMODEM update is for WP-0.5; USART1 is the only one
the application analysis ties to the ESP32. The ESP32 link parameters do not change between bootloader and application.

## 7. Cross-check against the board photos

| Photo evidence | Firmware finding | Result |
|---|---|---|
| Fan connector `24v GND 5v PWM BRK FG` | PA1 clock output, PA0 tach, PC2 control | Agrees on three signals. Silkscreen says `PWM`; firmware sends a frequency at fixed 50 % duty. `BRK` ↔ PC2 unproven. |
| `BOT_DOOR GND` | PB4 input, 1 = open | Agrees (switch to ground, external pull-up implied) |
| PM header `RX TX SET GND 5V` | USART6 + two control GPIOs (PA15, PC10) | Agrees; one of PA15/PC10 is `SET`, the other is not on this header (unknown) |
| Sensor header `SDA 3.3v STATE GND SCL` | T/RH on I2C1 | Agrees on the bus; no GPIO for `STATE` was found in v17 |
| 5-pin `SCL GND LED_ON 3.3V SDA` | RFID reader on I2C1 with reset on PB8; PB9 static high | Plausible match (which header carries the RFID board is unprobed) |
| J6 `SCL SDA INT RESET SDIN D/C S_SCL CS RED ORG GRN` | I2C3 + PC7; PC6; PB15, PB14, PB13, PB12; three PWM LEDs | Agrees signal for signal |
| ESP32 link on IO16/IO17, 115200 8N1 | USART1 PA9/PA10, 115200 8N1 | Agrees on parameters; the trace itself is unprobed |
| J9 SWD with SWO | PA13/PA14 untouched, PB3 untouched | Agrees |

Photos cannot show: which MCU pin each connector pin reaches, pull resistors, the crystal value (unless the marking is legible).

## 8. Open questions and bench checks (most blocking first)

1. PC2 ↔ `BRK`? Active level, and what the fan does with it (continuity + scope during stop). Blocks the fan driver's stop path and S1.
2. Crystal marking (16 MHz expected). Blocks the clock configuration in `board-3h`.
3. Fan: clock frequency → RPM relation, and FG pulses per revolution (scope PA1 and PA0 at two speeds). Blocks closed-loop control.
4. Door input: external pull-up present, level with the connector unplugged. Blocks the fail-safe argument for S1.
5. PB14 D/C polarity and PB12 chip-select behaviour (logic analyser on J6). Blocks the display driver.
6. PA15 versus PC10: which is PM `SET`, what the other one switches.
7. Touch controller part number (7-bit address 0x10 on I2C3); confirm the T/RH (0x44) and RFID (0x28) addresses with a bus scan.
8. PB9 purpose. (PB8: resolved on the bench, the RFID reader runs with it low.)
9. USART2 destination (test pads?). Useful for our own defmt-less debug output.
10. Which LED colour is on PB0, PA6, PA7.

## 9. Review record

- Analysis and document: orchestrator. Every [C] row was derived from the listing and the init trace by the author.
- Independent citation review by a second model family (Codex worker, 2026-11-12): all cited addresses of the four §5 rows (PA1, PA0,
  PC2, PB4) and of PC8, PC7, PC6, PC12 and the I2C1 RFID membership were looked up and found to show what the row claims. Three items
  came back "cannot tell from the cited sites alone" and were handled as follows: PB14's D/C role is now [V]; USART1/USART6 keep [C]
  for the peripheral role on the strength of the whole-image handle search described in §1, with routing left [V]. The reviewer also
  spotted the device-address arguments now reported in §4.3.
- Not reviewed by a second party: clock table, DMA table, bootloader section.

## 10. Implications for the Rust BSP (recommendations, nothing changed here)

- **Time driver.** `mcu/Cargo.toml` provisionally selects `time-driver-tim5`. v17 uses TIM5_CH2 on PA1 for the fan clock. PA1's
  only other timer function is TIM2_CH2 (AF1). Either keep TIM5 for the fan and move the embassy time driver to a timer v17 leaves
  unused (TIM2, TIM4, TIM9–TIM12), or drive the fan from TIM2 and keep TIM5. Decide in WP-2.2; the provisional setting must not survive.
- **Fan driver.** Frequency-output driver (fixed 50 % duty) plus an edge counter on PA0; not a duty-cycle PWM driver.
- **UARTs.** USART1 with DMA2 Stream 2 (RX) / Stream 7 (TX); USART6 with DMA2 Stream 1 (RX); USART2 free for logs.
- **I2C1** is shared by three devices: use a shared-bus mutex (`embassy-sync`), as v17 does.
- **Clocks.** HSE 16 MHz (once confirmed) → PLL M 8, N 56, P 2 → 56 MHz; APB1 /2. Keeping stock clocks keeps stock baud-rate error.
- **Watchdog.** v17 runs the IWDG at ≈ 4.1 s. A bootloader hand-over with the IWDG already running must be assumed until WP-0.5 says otherwise.
- **Renode platform** (`sim/renode/platforms`): wire the board model to these pins once WP-2.2 adopts them.
