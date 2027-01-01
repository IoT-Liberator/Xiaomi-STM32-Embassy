# Clock tree and shared buses

[Board declarations](../../mcu/boards/purifier/mod.rs) select the oscillator
and system frequency. [Processor limits](../../mcu/processors/lib.rs) and
[component timing](../../mcu/crates/drivers/timing.rs) constrain the result.
The [resolver](../../mcu/crates/bus-config/src/lib.rs) is used by the
[hardware adapter](../../mcu/boards/purifier-boards/src/clocks/) and
[inspection tool](../../mcu/xtask/src/inspect.rs).

```mermaid
flowchart TD
    Source["Oscillator + requested SYSCLK"] --> PLL["Processor PLL and dividers"]
    PLL --> AHB["AHB"]
    AHB --> APB1["APB1"]
    AHB --> APB2["APB2"]
    AHB --> Time["SysTick or executor timebase"]
    APB1 --> SPI["SPI2 divider"]
    Screen["Display cycle and GPIO ceiling"] --> SPI
    APB1 --> I2C["I²C timing"]
    PLL --> I2C
    Shared["Board bus limits and attached devices"] --> I2C
    APB1 & APB2 --> Serial["UART baud divisors"]
    Protocol["Serial protocol baud rates"] --> Serial
    APB1 & APB2 --> Timers["Timer input clocks"]
    Timers --> Plan["Resource plan"]
    Plan --> PWM["Motor, buzzer and indicator timers"]
    Plan --> Deadline["Independent motor deadline"]
    LSI["Low-speed internal oscillator"] --> Watchdog["Independent watchdog"]
```

## Worked example

[AC-M6-B01](../../mcu/boards/purifier/ac_m6_b01.rs) requests 56 MHz
from an inferred 16 MHz crystal. APB1 runs at 28 MHz. The SSD1327
requires at least 220 ns per serial clock at 1.65–2.1 V and 160 ns
at 2.1–3.5 V. The driver uses 220 ns because the panel rail has yet to
be measured. Dividing by four gives 7 MHz and a cycle of about 143 ns.
The next allowed prescaler gives 3.5 MHz and about 286 ns.
[The SPI solver](../../mcu/crates/bus-config/src/spi.rs) also checks
pulse widths and derives setup and hold cycles. Consult the four-wire
tables in [SSD1327 revision 1.8](https://www.crystalfontz.com/controllers/uploaded/SSD1327_1.8.pdf#page=59)
and [SSD1320 revision 1.0](https://www.bolymin.com.tw/uploadfiles/862/IC-Controller-Datasheet/ssd1320_v1.0.pdf#page=35).

| Assembly | Display | SPI2 kernel | Divisor | Serial rate | 6,144-byte payload | SCK/MOSI drive | Limiting constraint |
| --- | --- | ---: | ---: | ---: | ---: | --- | --- |
| 3H | SSD1327 | 28 MHz | 8 | 3.5 MHz | 14.04 ms | Very high | Controller |
| Elite | SSD1327 | 36 MHz | 8 | 4.5 MHz | 10.92 ms | High | Controller |
| 4 and 4 Pro | SSD1327 | 36 MHz | 8 | 4.5 MHz | 10.92 ms | 10 MHz output mode | Controller |
| Smartmi | SSD1320 | 60 MHz | 8 | 7.5 MHz | 6.55 ms | 10 MHz output mode | Pad frequency ceiling |

The SSD1320 specifies a minimum cycle of 66 ns. Both controllers require
rise and fall times of at most 15 ns. The resolver budgets an edge in
each half-cycle in addition to the required pulse and data windows.
PB13 and PB15 use the drive shown above. CS and D/C keep their slower
GPIO settings. The resolver adds a control-line transition allowance of
100 ns on the STM32F412 and 56 ns on GD32 before rounding setup and hold
to core cycles. The resulting setup/hold counts are 7/7 for 3H, 9/9 for
Elite, 6/6 for 4 and 4 Pro and 10/9 for Smartmi.

The pad declarations use 6 ns at 30 pF for STM32F412 very high drive,
10 ns at 40 pF for STM32F412 high drive and 6 ns at 50 pF for the GD32
10 MHz output mode at the documented supply and temperature conditions.
GD32 2 MHz drive allows a 56 ns transition at the same stated load.
Lowering the SPI frequency alone cannot meet a controller's rise/fall
limit. See [STM32F412 DS11139 table 59](https://www.st.com/resource/en/datasheet/stm32f412re.pdf#page=125)
and [GD32F303xx revision 3.2 table 4-24](https://www.gd32mcu.com/data/documents/datasheet/GD32F303xx%20Datasheet%20Rev3.2.pdf#page=71).

The table gives calculated payload time. Commands, setup, DMA and
executor latency add to it. Emulator checks cover register settings
and transfers. The panel supply, board loads, electrical edges and
EMI margins require physical measurements.

## Shared I²C

The [bus resolver](../../mcu/crates/bus-config/src/i2c.rs) limits each
bus by its wiring and all possible devices, including those being probed.
Elite I²C1 uses 400 kHz for storage and the reader. Its I²C3 stays at
100 kHz for the climate sensor, touch controller and optional gas probe. The remaining purifier buses retain 100 kHz where
rise times or installed alternatives are unqualified for Fast mode.
The EEPROM's internal page write time still applies after the bus is free.

Run `cargo xtask inspect --product mb3 --explain` from `mcu/` for rates,
addresses, BRR values, signed baud errors and the binding to the
[peripheral resource plan](resources.md). To exercise 48 and 96 MHz without
changing the production declaration, run the [clock experiment](../../sim/cortexsim/configuration_trial.sh)
from the repository root with an existing scratch directory. The fixture
checks the configured registers independently from the resolver.

## STM32F030

The active PCB declaration supplies the internal-oscillator clock plan.
The [polled peripheral adapter](../../mcu/boards/stm32f0-wiring/peripherals/mod.rs)
switches to HSI before reconfiguring the PLL and flash wait states.
USART1 uses APB2 and USART2 uses APB1. I²C1 selects SYSCLK and I²C2
uses APB1. At the selected 48 MHz both resolve Standard-mode TIMINGR
to `0x30E33A3B`. The two SCL phases span 59 and 60 prescaled ticks at
/4. Two kernel cycles per transition limit the zero-delay model to
100 kHz. Synchronization, filters and edge times lengthen the period.
See [ST AN4235 §2.2.4](https://www.st.com/resource/en/application_note/dm00074956-i2c-timing-configuration-tool-for-stm32f3xxxx-and-stm32f0xxxx-microcontrollers-stmicroelectronics.pdf#page=11).
The [cooperative resource plan](../../mcu/products/purifier/segment_resources.rs)
supplies the 1 kHz foreground clock, 1 MHz waveform counters and 20 ms
motor deadline to the [cooperative runtime](../../mcu/apps/purifier/src/runtime/cooperative/). The independent watchdog keeps
its timeout through the separate LSI clock. TIM6 paces the 20 Hz
segment display sampling. The foreground shifts one byte per pass
with instruction-paced edges. Panel edge limits remain unverified.

The [fan and humidifier simulator probes](../../sim/cortexsim/firmware/fan_humidifier/)
take their clock from the selected board as well. Capture ticks and
I²C timing apply to the simulator model. The observed clock settings
alone establish neither the exact physical MCU nor electrical timing.
