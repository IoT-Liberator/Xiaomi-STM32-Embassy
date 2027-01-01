# Virtual purifier boards

The [assembly declarations](../assembly/topology/declarations.rs) describe the nine virtual purifiers. Eight use the firmware's public board declarations for their wiring. The ninth, `mb5a`, is a reference-only model from the legacy simulator. [ProductBoard](../assembly/mod.rs) attaches devices and owns the virtual clock, reset path and companion UART. The [scenario profile](../tests/harness/profile.rs), [segmented scenarios](../tests/segmented.rs) and [model expectations](../tests/functions/model_expectations.md) supply independent expectations. Keep those independent of the assembly and use the declarations to select a machine.

## Assemblies

The addresses below are application vector addresses. UART and bus names use the STM32 numbering used by the simulator. On GD32, for example, STM32 USART1, I²C1 and TIM2 correspond to GD32 USART0, I²C0 and TIMER1. EEPROM and RFID use 7-bit addresses 0x50 and 0x28. Climate uses 0x44 and, where fitted to the model, gas sensing uses 0x58.

| Assembly | Processor model | Nominal SYSCLK | Vectors | Companion / particles | EEPROM and RFID / climate | Display and inputs |
| --- | --- | --- | --- | --- | --- | --- |
| [3H · mb3](../../../docs/boards/purifier/ac-m6-b01.md) | STM32F412RE | 56 MHz | 0x0800C200 | USART1 / USART6 | I²C1 / SHT3x on I²C1 | SPI2 SSD1327, rear button, PC7 touch IRQ |
| [Elite · meb1](../../../docs/boards/purifier/meb1-board.md) | STM32F412RE | 72 MHz | 0x08008000 | USART1 / USART2 | I²C1 / SHT4x on I²C3 | SPI2 SSD1327, touch at 0x15 on I²C3 with PA10 IRQ |
| [3C · mb4](../../../docs/boards/purifier/mb4-board.md) | STM32F030C8 | 48 MHz | 0x08002000 | USART1 / USART2 | I²C2, no RFID / none | Two-wire segmented, power PB14 and second key PB13 |
| [3C · mb4a](../../../docs/boards/purifier/mb4a-board.md) | STM32F030C8 | 48 MHz | 0x08002000 | USART1 / USART2 | I²C2, no RFID / none | Two-wire segmented, power PB13 and second key PB14 |
| [4 · mb5](../../../docs/boards/purifier/mb5-board.md) | GD32F303RC | 72 MHz | 0x08008000 | USART1 / UART4 | I²C1 / SHT4x on I²C1 | SPI2 SSD1327, three buttons, upper lid |
| 4 · mb5a | STM32F412RE assumed | 72 MHz (legacy) | 0x0800C200 | USART1 / channel 3, physical UART pads unknown | I²C1 / SHT4x on I²C1 | SPI2 SSD1327, three buttons, upper lid, see limits below |
| [4 Lite · rmb1](../../../docs/boards/purifier/rmb1-board.md) | STM32F030C8 | 48 MHz | 0x08002000 | USART2 / USART1 | I²C1, no RFID / SHT4x on I²C2 | Three-wire segmented, two buttons, PA11 held high for normal boot |
| [4 Pro · vb4](../../../docs/boards/purifier/ac-m15-sc-b01.md) | GD32F303RC | 72 MHz | 0x08008000 | UART4 / USART2 | I²C2 / SHT4x on I²C2 | SPI2 SSD1327, three buttons, upper lid |
| [Smartmi · za1](../../../docs/boards/purifier/za1-board.md) | GD32F303RE assumed | 120 MHz | 0x08002000 | USART2 / UART4 | I²C1 / SHT3x and SGP30 model on I²C2 | SPI2 SSD1320 via DMA, two buttons, USART1 gestures |

See the [clock tree](../../../docs/architecture/clock-tree.md) for the firmware clock configuration. The emulator's chip model describes the resources available to a test. The fitted MCU package and capacity remain uncertain for the small-board variants and Smartmi. The table describes simulated connectivity. The linked pin maps distinguish observations, board-specific evidence and unknowns.

`mb5a` has no production board or qualified loader binding. Its slot and peripheral settings are inherited or inferred fixture inputs. The short-press function of PC9, the function of PA15 on the connected sensor, the colours behind the observed PA6, PA7 and PB0 PWM outputs and the electrical roles of PA5, PA11, PC3 and PC7 remain unqualified. A legacy observation of a signal cannot establish electrical ownership, pinout or installation eligibility.

## Device behavior and limits

- **Fan and contacts.** The model counts starts and tach pulses. Its assumed inertia, coast-down, pulses per revolution and electrical inputs depend on the chosen fixture. Test traces measure simulated drive and feedback, not physical shaft speed. The electrical roles of 3C PB2 and the 4 Lite PA7 and PB0 remain uncertain. Legacy 3C observations of PA8, mb4 PC13 and mb4a PB5 are evidence of signal transitions. Their physical load connections still require qualification. The upper lid and filter door are separate contacts where both are modeled.
- **Particle UART.** The standard transfer fixture uses synthetic 0x44 frames. The streaming fixture starts with an awake 0x42 sensor. With modeled control enabled, other fixtures can start the sensor asleep and make it observe the configured control input. Tests also deliver 0x43 frames and model command responses, stream interruption and recovery independently. The simulation cannot establish sensor variant, physical TX continuity or calibration. The presence of a simulated control pin does not establish a supply switch, SET input or reset function.
- **Electrical buses.** Drivers operate against modeled bus transactions. The strict check in the [harness](../tests/harness/sim.rs) catches unmodeled accesses. The [bus scenarios](../tests/sensor_bus.rs) exercise a held SDA, a stuck controller, arbitration loss and bus errors. The model includes an SDA hold when a read acknowledges an extra byte and attempts STOP while the next data bit drives low.
- **Inputs and outputs.** Elite's touch model reports key bits at register 0x22 and clears the latched low interrupt on a status read. The chime has a strike pulse distinct from its carrier. Audio decay is unqualified. Smartmi's synthetic UART gesture source sends test packets and supplies no assumed setup reply. The segmented display models decode their two- or three-wire write streams, with no modeled key readback through the display driver. SSD1327 command 0xCB is tolerated without a modeled effect. Complementary outputs are only modeled where supported. In particular PB15 belongs to the modeled display data path.
- **I²C devices.** SHT3x, SHT4x and the gas models implement their fixture protocols. Gas values and response times are synthetic. The tag reader models supported CLRC663 CRC and timer modes, including StopRx after the first four response bits. Probe outputs are evidence about the simulated transaction.
- **Country response.** The [reference stimuli](../assembly/stimuli.rs) select the bare country-code reply for mb4a. A fixture can set `host_bare_country` independently of the [board wiring](../assembly/topology/declarations.rs). See the [host connection](../assembly/mod.rs).
- **Startup and storage.** The EEPROM is erased except for the declaration's marker or bytes supplied by the fixture. The 3H marker is at 0x20, as are the 4-family markers used by the relevant assemblies. The optional alias at the start of flash is a synthetic vector stub. The packaged application and authorized full-flash boot tests exercise distinct paths. See [loader scenarios](../../stock-bootloader/README.md) and [timing](SCENARIO_TIMING.md) for what each measures.

## Provenance

The virtual devices and legacy board and timing material trace to [CortexSim at 72932f29](https://github.com/IoT-Liberator/CortexSim/tree/72932f296ee5d24aa9073d542d4b685ed753e706). See the [copied MIT license](../CortexSim-LICENSE) and [notices](../CortexSim-NOTICE). The [local dependencies](../Cargo.toml) record the actual pin. The [stock comparison](../../comparison/README.md) uses authorized fixtures independently of normal candidate tests. Passing simulation establishes agreement with the modeled stimulus and oracle. Hardware installation and recovery have their own qualification.

## Interpreting fan speed

The [runner](../runner/cli.rs) prints the processor family from the declaration,
the compatible peripheral map, the CortexSim chip description and the actual
fan parameters used in the run. The [fitted drive](../../../mcu/products/purifier/motor.rs)
supplies its tachometer calibration. The [load fixture](../components/fan.rs)
supplies the feedback ratio, delay and inertia. For the simulation-only
mb5a reference the 15-pulse tachometer remains an assumption.
The direct profile models one feedback pulse per command period. At 15 pulses
per revolution, 97 Hz corresponds to 388 RPM. The divided profile emits one
pulse every ten periods for the protocol-1 mb3 reference. Selecting a
particle stream alone leaves the feedback ratio unchanged. This fixture models
38.8 RPM at the same command. Use `--bench-fan` to select direct feedback on
any assembly. The [paired startup scenario](../tests/harness/lockstep.rs)
uses direct feedback and an H44 stream for all eight product profiles.
