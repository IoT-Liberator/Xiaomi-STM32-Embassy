# Controller documentation

[Air purifiers](#air-purifiers) · [Standing fans](FAN.md) · [Evaporative humidifier](HUMIDIFIER.md) · [Local validation](LOCAL_VALIDATION.md)

## Smartmi fans and humidifier

For a model ID starting with `zhimi.fan.` or `zhimi.humidifier.`, use the
guides below. The Smartmi air purifier (`zhimi.airpurifier.za1`) is an
[OLED board](#air-purifiers).

| Task | Start here |
| --- | --- |
| Set speed, swing or a timer and interpret a stall | [Fan guide](FAN.md) · [ZA3, ZA4 and ZA5 application](../mcu/apps/fan/) |
| Trace water level and humidity through an automatic cycle | [Humidifier guide](HUMIDIFIER.md) · [CA4 application](../mcu/apps/humidifier/) |
| Identify the physical indicators and display connections | [Control panels](SMARTMI_BOARDS.md#control-panels) |
| Identify a board, peripheral or revision | [Pin maps and evidence](SMARTMI_BOARDS.md) · [Radio identities](../mcu/crates/smartmi-link/src/identity.rs) |
| Find the test for a specific function | [Smartmi scenario matrix](FUNCTIONS.md#smartmi-fans-and-humidifier) |
| Run a simulation or interpret a difference | [Host tests](LOCAL_VALIDATION.md#smartmi-fans-and-humidifier) · [CortexSim probe](../sim/cortexsim/firmware/fan_humidifier/README.md) · [Reference comparisons](../sim/comparison/smartmi/README.md) |

## Air purifiers

[Architecture](ARCHITECTURE.md) · [Build the firmware](../README.md#build-a-controller) · [Run local tests](LOCAL_VALIDATION.md) · [Compare boards](PURIFIER_PROFILES.md)

[Display walkthrough](UI_GALLERY.md) · [Xiaomi UI comparison](UI_COMPARISON.md) · [Source map](SOURCE_MAP.md) · [MIIO extensions](MIIO_EXTENSIONS.md#applicability)

Start with the model identifier on the MIIO link. The board identifier
selects the pin assignments. The selector also determines the [image format](IMAGE_FORMAT.md).

All five OLED boards have a [register probe](../mcu/boards/purifier-boards/PORTS.md),
[packed application tests](../sim/cortexsim/README.md), optional
[original firmware tests](../sim/stock-bootloader/README.md#original-firmware-startup)
and [paired ESP32 scenarios](END_TO_END_SIMULATION.md). The last column
shows where the original firmware starts in the private startup test.

| Board | Pin assignments | Implementation | Original firmware entry |
| --- | --- | --- | --- |
| 3H · `mb3` | [AC-M6-B01](PINMAP_MB3.md) | [mb3.rs](../mcu/boards/purifier-boards/src/board/mb3.rs) | [Loader](STOCK_BOOTLOADER.md) at flash reset |
| Elite · `meb1` | [Elite](PINMAP_MEB1.md) | [meb1.rs](../mcu/boards/purifier-boards/src/board/meb1.rs) | Application at `0x08008000` |
| 4 · `mb5` | [4](PINMAP_MB5.md) | [mb5.rs](../mcu/boards/purifier-boards/src/board/mb5.rs) | Application at `0x08008000` |
| 4 Pro · `vb4` | [4 Pro](PINMAP_VB4.md) | [vb4.rs](../mcu/boards/purifier-boards/src/board/vb4.rs) | Application at `0x08008000` |
| Smartmi · `za1` | [Smartmi](PINMAP_ZA1.md) | [za1.rs](../mcu/boards/purifier-boards/src/board/za1.rs) | Application at `0x08002000` |
| 3C · `mb4` | [3C mb4](PINMAP_MB4.md) | [mb4.rs](../mcu/boards/purifier-boards/src/board/mb4.rs) | Application at `0x08002000` |
| 3C · `mb4a` | [3C mb4a](PINMAP_MB4A.md) | [mb4a.rs](../mcu/boards/purifier-boards/src/board/mb4a.rs) | Application at `0x08002000` |
| 4 Lite · `rmb1` | [4 Lite](PINMAP_RMB1.md) | [rmb1.rs](../mcu/boards/purifier-boards/src/board/rmb1.rs) | Application at `0x08002000` |

Both 3C revisions and 4 Lite boot from the packed application vectors in
the [Cortex-M0 scenarios](../sim/cortexsim/tests/segmented.rs). The
[segment panel guide](../sim/cortexsim/firmware/segmented/README.md)
describes their key layouts, sensor inputs and simulated radio. These tests
use a synthetic host and do not establish ESP32 or Matter interoperability.
The [comparison matrix](../sim/comparison/README.md) covers all seven models.

All seven purifiers run [purifier](../mcu/apps/purifier/src/main.rs).
The [board bindings](../mcu/boards/purifier-boards/PORTS.md) connect each
pin map to the [peripheral drivers](../mcu/boards/purifier-boards/src/drivers/).
The simulator supplies a serial host model. GPIO and timer replay can confirm
a mapping in software. It cannot establish the electrical state of a real
board or the response of its motor.

## Build and verification

[Source readability](SOURCE_READABILITY.md) connects implementation decisions,
experiments and their limits. [Contributor instructions](../AGENTS.md) describe
the ownership boundaries for changes.

| Task | Reference |
| --- | --- |
| See what each model can do, and which image ran on a unit | [Expected functions](../sim/cortexsim/tests/functions/model_expectations.md) · [How each function is tested](FUNCTIONS.md) · [Runs on real units](UNITS.md) |
| Select the application and inspect outputs | [Build targets](BUILD_TARGETS.md) · [Workspace commands](../mcu/README.md) · [Dependencies](DEPENDENCIES.md) |
| Pack or check a transfer | [Image formats and vector addresses](IMAGE_FORMAT.md) |
| Run a test or interpret a failure | [Local validation](LOCAL_VALIDATION.md) · [Simulation scenarios](../sim/cortexsim/README.md) · [Simulation limits](SIMULATION.md) · [CI coverage](CI.md) |

## Controls, sensors and display

| Topic | Reference |
| --- | --- |
| Purifier fan control | [Control and speed profiles](PURIFIER_PROFILES.md) · [Auto curves](AUTO_CURVE.md) · [Supervisor](SUPERVISOR.md) · [Door, tachometer and PWM](DRIVERS_DOOR_FAN.md) |
| Failure response | [Fault stops](FAULT_STOP.md) · [Deadlines and timer gates](SUPERVISOR_DEADLINE.md) |
| Particle sensing | [Driver and calibration](DRIVER_PMS.md) · [UART capture and LAN client](PARTICLE_DIAGNOSTICS.md) · [PMS5003 UART](PMS5003_UART.md) · [PM2008M UART](PM2008M_UART.md) |
| Climate and gas | [Temperature and humidity](DRIVER_TH.md) · [Smartmi gas processing](../mcu/crates/product-inputs/src/gas.rs) |
| Settings and filter | [I2C buses](DRIVER_I2C.md) · [EEPROM driver](DRIVER_EEPROM.md) · [Field layouts](EEPROM_LAYOUT.md) · [RFID](DRIVER_RFID.md) · [Filter life](FILTER_LIFE.md) |
| Panel | [Input behavior](PANEL_INPUT.md) · [Buttons](DRIVER_BUTTON.md) · [OLED transport](DRIVER_OLED.md) · [UI and fonts](UI_OLED.md) · [Segment display firmware](../sim/cortexsim/firmware/segmented/README.md) · [Buzzer](DRIVER_BUZZER.md) |
| Serial interface | [Link service](LINK_SERVICE.md) · [MIIO properties](MIIO_PARITY.md) · [Service 91](MIIO_EXTENSIONS.md) · [Cooperative Auto and external sources](EXTERNAL_AIR.md) |

## Boot and update

Only 3H and 4 Pro are eligible for release with a matching [unit run](UNITS.md).
Elite, 4 and Smartmi have simulated update paths. Both 3C revisions and
4 Lite reject MCU updates and remain outside the installer.

[Installation, restoration and release](INSTALL_AND_RELEASE.md) follows a file from the
build to a unit and back to the original firmware.

[Update entry](UPDATE_ENTRY.md) identifies the receiver for each board.
The 3H application sets a flag. The 4, 4 Pro and Smartmi write a page
mark. Elite receives and checks the file itself before writing its mark.
The [image formats](IMAGE_FORMAT.md) show why the 3H flag address would
overlap code or vectors on the others.

- [Reset and fault policy](FAULT_STOP.md) covers all eight profiles.
  [Segment safety scenarios](../sim/cortexsim/tests/segmented/protection.rs)
  check the watchdog and warm-reset motor inhibit on the three other profiles.
- [3H handoff](HANDOFF.md) and [boot attempts](BOOT_ATTEMPT.md) explain
  entry through the slot vectors and the return to the loader.
- The [3H loader suite](../sim/stock-bootloader/README.md#public-tests)
  uses [stand-ins](../sim/standin/README.md) or an optional loader capture.
  The [paired update](END_TO_END_SIMULATION.md#update-of-the-3h) uses the stand-ins.

## Glossary

| Word | Meaning |
| --- | --- |
| Controller, MCU | The microcontroller this firmware is for. It runs the fan, the sensors and the display |
| Host | What is at the other end of the serial link: the Wi-Fi processor, an ESP32 |
| Original, stock | Firmware of the manufacturer, on the controller or on the host |
| Companion | [Our firmware for the host](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter) |
| v17, v27 | Versions of original controller firmware: 17 is that of the 3H, 27 that of the 4 Pro |
| MIIO | The text protocol on the serial link. The controller asks with `get_down`, the host answers with a command or `down none` |
| `3:4`, `9:2` | A property, action or event of MIIO, as service and number. The same thing often has [another number on another model](MIIO_PARITY.md) |
| Service 91, extension | [Additional properties](MIIO_EXTENSIONS.md), with a [compact subset](MIIO_EXTENSIONS.md#segment-panel-profiles) on 3C and 4 Lite. Unsolicited extension reports require a host that has read `91:1` and still answers |
| Model selector | Build name from the [eight controller profiles](BUILD_TARGETS.md) |
| Board profile | Pin assignments and local input layout for a board. `mb4`, `mb4a` and `rmb1` select unsigned development builds |
| Segment display | Panel that lights fixed digits and indicators. The 3C and 4 Lite applications drive it through the board's serial wiring |
| Loader | The original program that runs first after a reset and starts the application. We never replace it |
| Slot | On the 3H, the area of the flash that holds an application with its header |
| Flag, mark | An update request stored in flash. The 3H writes a [flag](UPDATE_ENTRY.md#3h-handoff). [Elite](UPDATE_ENTRY.md#elite) and the [other OLED transfer boards](UPDATE_ENTRY.md#4-4-pro-and-smartmi) write a mark |
| Healthy mark | On OLED boards, sustained motor supervision qualifies the start even with a silent radio. [Three failed starts](BOOT_ATTEMPT.md) trigger the board's recovery path |
| Latch | A motor fault that stays until somebody clears it at the unit |
| Gate, deadline | On OLED boards a [timer gate](SUPERVISOR_DEADLINE.md) stops the fan clock if motor supervision is late. [3C and 4 Lite](FAULT_STOP.md#3c-and-4-lite) use a SysTick interrupt and a separate watchdog |
| Curve | [AutoCurve](AUTO_CURVE.md): fan speed as a continuous function of PM2.5, instead of steps |
| Coarse index | A number of some particle sensors for larger particles. It has no unit and is not PM10 |
| Stand-in | A small program of ours that behaves like an original one, so that [tests](../sim/standin/README.md) need no original file |
| Defect | A deliberate mistake that the [scenarios](../sim/cortexsim/README.md) have to notice |
