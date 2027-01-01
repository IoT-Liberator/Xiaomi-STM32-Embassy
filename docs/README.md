# Controller documentation

[Choose a product](products/README.md) · [Architecture](architecture/README.md) · [Read the code](development/source-map.md) · [Build and test](#build-and-verification) · [Glossary](#glossary)

Start with the exact model reported by the radio. Each product page links
to its declaration, pin map, processor and validation evidence. Run
`cargo xtask inspect --product mb3 --explain` from `mcu/` to inspect the
[resource plan](architecture/resources.md) without connecting a device.

| Question | Start here |
| --- | --- |
| What does the appliance do? | [Purifiers](apps/purifier/README.md) · [Fans](apps/fan/README.md) · [Humidifier](apps/humidifier/README.md) |
| What appears on the screen? | [Display walkthrough](gallery/walkthrough/README.md) · [Comparison with Xiaomi](gallery/comparison/README.md) |
| How is it wired? | [Purifier boards](#air-purifiers) · [Fan and humidifier boards](boards/smartmi.md) · [Processors](processors/README.md) · [Drivers](drivers/README.md) |
| What does the radio exchange? | [MIIO](protocols/miio/README.md) · [MIoT](protocols/miot/README.md) · [Service 91](protocols/service-91/README.md) |
| What has run on a device? | [Unit history](validation/units.md) · [Simulation limits](simulation/README.md) · [Boot and update](#boot-and-update) |

## Smartmi fans and humidifier

For a model ID starting with `zhimi.fan.` or `zhimi.humidifier.`, use the
guides below. The Smartmi air purifier (`zhimi.airpurifier.za1`) is an
[OLED board](#air-purifiers).

| Task | Start here |
| --- | --- |
| Set speed, swing or a timer and interpret a stall | [Fan guide](apps/fan/README.md) · [ZA3, ZA4 and ZA5 application](../mcu/apps/fan/) |
| Trace water level and humidity through an automatic cycle | [Humidifier guide](apps/humidifier/README.md) · [CA4 application](../mcu/apps/humidifier/) |
| Identify the physical indicators and display connections | [Control panels](boards/smartmi.md#control-panels) |
| Identify a board, peripheral or revision | [Pin maps and evidence](boards/smartmi.md) · [Product identities](products/README.md) |
| Find the test for a specific function | [Smartmi scenario matrix](validation/functions.md#smartmi-fans-and-humidifier) |
| Run a simulation or interpret a difference | [Host tests](validation/README.md#smartmi-fans-and-humidifier) · [CortexSim probe](../sim/cortexsim/firmware/fan_humidifier/README.md) · [Reference comparisons](../sim/comparison/smartmi/README.md) |

## Air purifiers

The [purifier directory](products/purifier/README.md) lists the eight
product selectors, including the two 3C board profiles. Each declaration
selects a physical assembly and a
[loader contract](firmware/image-formats.md). A provisional identifier
records a circuit whose PCB marking needs confirmation.

All five OLED boards have a [register probe](../mcu/boards/purifier-boards/PORTS.md),
[packed application tests](../sim/cortexsim/README.md), optional
[original firmware tests](../sim/stock-bootloader/README.md#original-firmware-startup)
and [paired ESP32 scenarios](simulation/paired-controllers.md). The last column
shows where the original firmware starts in the private startup test.

| Product | Board evidence | Declarations | Original firmware entry |
| --- | --- | --- | --- |
| [3H · `mb3`](products/purifier/mb3.md) | [AC-M6-B01 · REV 3-XR](boards/purifier/ac-m6-b01.md) | [Product](../mcu/products/purifier/mb3/mod.rs) · [Board](../mcu/boards/purifier/ac_m6_b01.rs) | [Loader](firmware/bootloaders.md) at flash reset |
| [Elite · `meb1`](products/purifier/meb1.md) | [provisional meb1](boards/purifier/meb1-board.md) | [Product](../mcu/products/purifier/meb1/mod.rs) · [Board](../mcu/boards/purifier/meb1_board.rs) | Application at `0x08008000` |
| [4 · `mb5`](products/purifier/mb5.md) | [provisional mb5](boards/purifier/mb5-board.md) | [Product](../mcu/products/purifier/mb5/mod.rs) · [Board](../mcu/boards/purifier/mb5_board.rs) | Application at `0x08008000` |
| [4 Pro · `vb4`](products/purifier/vb4.md) | [AC-M15-SC_B01 · revision 1.5](boards/purifier/ac-m15-sc-b01.md) | [Product](../mcu/products/purifier/vb4/mod.rs) · [Board](../mcu/boards/purifier/ac_m15_sc_b01.rs) | Application at `0x08008000` |
| [Smartmi · `za1`](products/purifier/za1.md) | [provisional za1](boards/purifier/za1-board.md) | [Product](../mcu/products/purifier/za1/mod.rs) · [Board](../mcu/boards/purifier/za1_board.rs) | Application at `0x08002000` |
| [3C · `mb4`](products/purifier/mb4.md) | [provisional mb4](boards/purifier/mb4-board.md) | [Product](../mcu/products/purifier/mb4/mod.rs) · [Board](../mcu/boards/purifier/mb4_board.rs) | Application at `0x08002000` |
| [3C · `mb4a`](products/purifier/mb4a.md) | [provisional mb4a](boards/purifier/mb4a-board.md) | [Product](../mcu/products/purifier/mb4a/mod.rs) · [Board](../mcu/boards/purifier/mb4a_board.rs) | Application at `0x08002000` |
| [4 Lite · `rmb1`](products/purifier/rmb1.md) | [provisional rmb1](boards/purifier/rmb1-board.md) | [Product](../mcu/products/purifier/rmb1/mod.rs) · [Board](../mcu/boards/purifier/rmb1_board.rs) | Application at `0x08002000` |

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

[Source readability](development/readability.md) connects implementation decisions,
experiments and their limits. [Contributor instructions](../AGENTS.md) describe
the ownership boundaries for changes.

| Task | Reference |
| --- | --- |
| See what each model can do, and which image ran on a unit | [Expected functions](../sim/cortexsim/tests/functions/model_expectations.md) · [How each function is tested](validation/functions.md) · [Runs on real units](validation/units.md) |
| Select the application and inspect outputs | [Build targets](development/build-targets.md) · [Workspace commands](../mcu/README.md) · [Dependencies](development/dependencies.md) |
| Pack or check a transfer | [Image formats and vector addresses](firmware/image-formats.md) |
| Run a test or interpret a failure | [Local validation](validation/README.md) · [Simulation scenarios](../sim/cortexsim/README.md) · [Simulation limits](simulation/README.md) · [CI coverage](development/ci.md) |

## Controls, sensors and display

| Topic | Reference |
| --- | --- |
| Purifier fan control | [Control and speed profiles](apps/purifier/README.md) · [Auto curves](apps/purifier/auto-curve.md) · [Supervisor](apps/purifier/motor-supervision.md) · [Door, tachometer and PWM](drivers/motors/contacts-and-feedback.md) |
| Failure response | [Fault stops](apps/purifier/fault-stop.md) · [Deadlines and timer gates](apps/purifier/motor-deadlines.md) |
| Particle sensing | [Driver and calibration](drivers/sensors/particles.md) · [UART capture and LAN client](protocols/service-91/particle-diagnostics.md) · [PMS5003 UART](drivers/sensors/pms5003-uart.md) · [PM2008M UART](drivers/sensors/pm2008m-uart.md) |
| Climate and gas | [Temperature and humidity](drivers/sensors/climate.md) · [Smartmi gas processing](../mcu/crates/product-inputs/src/gas.rs) |
| Settings and filter | [I2C buses](drivers/buses/i2c.md) · [EEPROM driver](drivers/storage/eeprom.md) · [Field layouts](apps/purifier/eeprom-layout.md) · [RFID](drivers/storage/rfid.md) · [Filter life](apps/purifier/filter-life.md) |
| Panel | [Input behavior](apps/purifier/controls.md) · [Buttons](drivers/inputs/buttons.md) · [OLED transport](drivers/displays/oled.md) · [UI and fonts](apps/purifier/oled.md) · [Segment display firmware](../sim/cortexsim/firmware/segmented/README.md) · [Buzzer](drivers/inputs/buzzer.md) |
| Serial interface | [Link service](protocols/miio/README.md) · [MIIO properties](protocols/miio/properties.md) · [Service 91](protocols/service-91/README.md) · [Cooperative Auto and external sources](protocols/service-91/external-air.md) |

## Boot and update

Only 3H and 4 Pro are eligible for release with a matching [unit run](validation/units.md).
Elite, 4 and Smartmi have simulated update paths. Both 3C revisions and
4 Lite reject MCU updates and remain outside the installer.

[Installation](firmware/installation.md) · [Signing and verification](firmware/signing.md) · [Recovery](firmware/recovery.md)

[Update entry](firmware/update-entry.md) identifies the receiver for each board.
The 3H application sets a flag. The 4, 4 Pro and Smartmi write a page
mark. Elite receives and checks the file itself before writing its mark.
The [image formats](firmware/image-formats.md) show why the 3H flag address would
overlap code or vectors on the others.

- [Reset and fault policy](apps/purifier/fault-stop.md) covers all eight profiles.
  [Segment safety scenarios](../sim/cortexsim/tests/segmented/protection.rs)
  check the watchdog and warm-reset motor inhibit on the three other profiles.
- [3H handoff](firmware/handoff.md) and [boot attempts](firmware/boot-attempt.md) explain
  entry through the slot vectors and the return to the loader.
- The [3H loader suite](../sim/stock-bootloader/README.md#public-tests)
  uses [stand-ins](../sim/standin/README.md) or an optional loader capture.
  The [paired update](simulation/paired-controllers.md#update-of-the-3h) uses the stand-ins.

## Glossary

| Word | Meaning |
| --- | --- |
| Controller, MCU | The microcontroller this firmware is for. It runs the fan, the sensors and the display |
| Host | What is at the other end of the serial link: the Wi-Fi processor, an ESP32 |
| Original, stock | Firmware of the manufacturer, on the controller or on the host |
| Companion | [Our firmware for the host](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter) |
| v17, v27 | Versions of original controller firmware: 17 is that of the 3H, 27 that of the 4 Pro |
| MIIO | The text protocol on the serial link. The controller asks with `get_down`, the host answers with a command or `down none` |
| `3:4`, `9:2` | A property, action or event of MIIO, as service and number. The same thing often has [another number on another model](protocols/miio/properties.md) |
| Service 91, extension | [Additional properties](protocols/service-91/README.md), with a [compact subset](protocols/service-91/README.md#segment-panel-profiles) on 3C and 4 Lite. Unsolicited extension reports require a host that has read `91:1` and still answers |
| Product selector | Identifier of a [product declaration](products/README.md) such as `mb3`. The [build commands](development/build-targets.md) accept purifier selectors through `--product` or `--board` |
| PCB revision | Marking on a physical board, distinct from a product name and a firmware version |
| Processor profile | [Core, memory, clock and vector constraints](processors/README.md) used to build or simulate the controller |
| Board profile | The physical wiring, source clock and components on one assembly |
| Segment display | Panel that lights fixed digits and indicators. The 3C and 4 Lite applications drive it through the board's serial wiring |
| Loader | The original program that runs first after a reset and starts the application. We never replace it |
| Slot | On the 3H, the area of the flash that holds an application with its header |
| Flag, mark | An update request stored in flash. The 3H writes a [flag](firmware/update-entry.md#3h-handoff). [Elite](firmware/update-entry.md#elite) and the [other OLED transfer boards](firmware/update-entry.md#4-4-pro-and-smartmi) write a mark |
| Healthy mark | On OLED boards, sustained motor supervision qualifies the start even with a silent radio. [Three failed starts](firmware/boot-attempt.md) trigger the board's recovery path |
| Latch | A motor fault that stays until somebody clears it at the unit |
| Gate, deadline | On OLED boards a [timer gate](apps/purifier/motor-deadlines.md) stops the fan clock if motor supervision is late. [3C and 4 Lite](apps/purifier/fault-stop.md#3c-and-4-lite) use a SysTick interrupt and a separate watchdog |
| Curve | [AutoCurve](apps/purifier/auto-curve.md): fan speed as a continuous function of PM2.5, instead of steps |
| Coarse index | A number of some particle sensors for larger particles. It has no unit and is not PM10 |
| Stand-in | A small program of ours that behaves like an original one, so that [tests](../sim/standin/README.md) need no original file |
| Defect | A deliberate mistake that the [scenarios](../sim/cortexsim/README.md) have to notice |
