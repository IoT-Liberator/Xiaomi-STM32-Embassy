# Air purifier controller documentation

[Build the firmware](../README.md#build-a-controller) · [Run local tests](LOCAL_VALIDATION.md) · [Compare boards](PURIFIER_PROFILES.md)

[OLED gallery](UI_GALLERY.md) · [MIIO extensions by model and sensor](MIIO_EXTENSIONS.md#applicability)

Start with the model identifier on the MIIO link. The board identifier
selects the pin assignments and the image format. A common controller
API does not imply interchangeable binaries.

All five have a [register probe](../mcu/boards/purifier-boards/PORTS.md),
[packed application tests](../sim/cortexsim/README.md), optional
[original firmware tests](../sim/stock-bootloader/README.md#original-firmware-startup)
and [paired ESP32 scenarios](END_TO_END_SIMULATION.md). The last column
shows where the original firmware starts in the private startup test.

| Board | Pin assignments | Implementation | Original firmware entry |
| --- | --- | --- | --- |
| 3H · `mb3` | [AC-M6-B01](PINMAP_AC-M6-B01.md) | [mb3.rs](../mcu/boards/purifier-boards/src/board/mb3.rs) | [Loader](STOCK_BOOTLOADER.md) at flash reset |
| Elite · `meb1` | [Elite](PINMAP_MEB1.md) | [meb1.rs](../mcu/boards/purifier-boards/src/board/meb1.rs) | Application at `0x08008000` |
| 4 · `mb5` | [4](PINMAP_MB5.md) | [mb5.rs](../mcu/boards/purifier-boards/src/board/mb5.rs) | Application at `0x08008000` |
| 4 Pro · `vb4` | [4 Pro](PINMAP_VB4.md) | [vb4.rs](../mcu/boards/purifier-boards/src/board/vb4.rs) | Application at `0x08008000` |
| Smartmi · `za1` | [Smartmi](PINMAP_ZA1.md) | [za1.rs](../mcu/boards/purifier-boards/src/board/za1.rs) | Application at `0x08002000` |

All five models run [purifier](../mcu/apps/purifier/src/main.rs).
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
| Fan control | [Control and speed profiles](PURIFIER_PROFILES.md) · [Auto curves](AUTO_CURVE.md) · [Supervisor](SUPERVISOR.md) · [Door, tachometer and PWM](DRIVERS_DOOR_FAN.md) |
| Failure response | [Fault stops](FAULT_STOP.md) · [Deadlines and timer gates](SUPERVISOR_DEADLINE.md) |
| Particle sensing | [Driver and calibration](DRIVER_PMS.md) · [PMS5003 UART](PMS5003_UART.md) · [PM2008M UART](PM2008M_UART.md) |
| Climate and gas | [Temperature and humidity](DRIVER_TH.md) · [Smartmi gas processing](../mcu/crates/product-inputs/src/gas.rs) |
| Settings and filter | [I2C buses](DRIVER_I2C.md) · [EEPROM driver](DRIVER_EEPROM.md) · [Field layouts](EEPROM_LAYOUT.md) · [RFID](DRIVER_RFID.md) · [Filter life](FILTER_LIFE.md) |
| Panel | [Input behavior](PANEL_INPUT.md) · [Buttons](DRIVER_BUTTON.md) · [OLED transport](DRIVER_OLED.md) · [UI and fonts](UI_OLED.md) · [Buzzer](DRIVER_BUZZER.md) |
| Serial interface | [Link service](LINK_SERVICE.md) · [MIIO properties](MIIO_PARITY.md) · [Service 91](MIIO_EXTENSIONS.md) |

## Boot and update

[Update entry](UPDATE_ENTRY.md) identifies the receiver for each board.
The 3H application sets a flag. The 4, 4 Pro and Smartmi write a page
mark. Elite receives and checks the file itself before writing its mark.
The [image formats](IMAGE_FORMAT.md) show why the 3H flag address would
overlap code or vectors on the others.

- [Reset and fault policy](FAULT_STOP.md) covers all five boards.
- [3H handoff](HANDOFF.md) and [boot attempts](BOOT_ATTEMPT.md) explain
  entry through the slot vectors and the return to the loader.
- The [3H loader suite](../sim/stock-bootloader/README.md#public-tests)
  uses [stand-ins](../sim/standin/README.md) or an optional loader capture.
  The [paired update](END_TO_END_SIMULATION.md#update-of-the-3h) uses the stand-ins.
