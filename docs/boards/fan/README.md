# Standing Fan pin maps

[Standing Fan 2](../../products/fan/za3.md) · [Standing Fan 2S](../../products/fan/za4.md) · [Standing Fan 3](../../products/fan/za5.md) · [Panel evidence](../smartmi.md#control-panels) · [Simulation limits](../smartmi.md#simulation-and-device-limits)

The [board library](../../../mcu/boards/fan/README.md) provides
[shared routes](../../../mcu/boards/fan/lib.rs) for three provisional maps. Compare [ZA3 and ZA4](../../../mcu/boards/fan/za3_za4.rs) with
[ZA5](../../../mcu/boards/fan/za5.rs). PCB revisions and fitted processor
markings remain unknown. TX and RX are relative to the MCU.

| Pins | Interface | ZA3 and ZA4 | ZA5 |
| --- | --- | --- | --- |
| PB6 TX, PB7 RX | USART1 AF0, 115200 baud, 8N1 | Radio with stock DMA | Radio with stock DMA |
| PB10 SCL, PB11 SDA | I²C2 AF1 | EEPROM `0x50` | EEPROM `0x50` and climate addresses `0x44`, `0x45` |
| Model-specific | Display bus | Unidentified | PA0 SCL, PA1 SDA, software I²C at `0x23` |
| PA5 | ADC1 channel 5 | External circuit unresolved | External circuit unresolved |
| PA9–PA12 | GPIO sequence | Stock oscillation sequence | Stock oscillation sequence |
| PB0, PA7 | Timer output mux | TIM3 CH3 AF1 and TIM14 CH1 AF4 | Same mux |
| PB8, PB9 | Timer output mux | TIM16 CH1 AF2 and TIM17 CH1 AF2 | Absent from the observed output map |
| PA3 | TIM15 CH2 AF0 | Input capture | Input capture |

Stock pinmux gives timer routes. It leaves the external drive assignments,
capture signal and conversion to physical units unresolved. The
[legacy reference experiments](../../../sim/comparison/smartmi/differences.md#sustained-fan-controls)
observed stopping without PA3 transitions and a separate restore sensitive to
PA4 stimuli. These observations establish behavior with those simulated
inputs. PA4 wiring, polarity and timing on a device remain open.
The [candidate capture scenario](../../../sim/cortexsim/tests/fan_humidifier/capture.rs) checks
rising edges, timestamps, overcapture and recovery with a simulated 1 MHz
counter. It supplies no RPM conversion or output drive.
The [ZA5 climate scenario](../../../sim/cortexsim/tests/fan_humidifier/climate.rs) uses an I²C2
peer with valid, busy and invalid responses.
