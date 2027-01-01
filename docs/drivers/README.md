# Component drivers

Start with the [board](../products/README.md) to identify each bus and pin.
The [device requirements](../../mcu/crates/drivers/timing.rs) describe its
clients. The [bus resolver](../../mcu/crates/bus-config/src/) combines their
timing limits with [processor clocks](../processors/README.md) and the
electrical limits of the selected board.

| Signal or device | Driver and evidence |
| --- | --- |
| Display | [OLED transfers and SPI rates](displays/oled.md) · [Segment panel](../../sim/cortexsim/firmware/segmented/README.md) · [Smartmi indicators](../boards/smartmi.md#control-panels) |
| Shared buses | [I²C wiring and recovery](buses/i2c.md) · [UART timing](../../mcu/crates/bus-config/src/uart.rs) |
| Particle sensor | [Driver](sensors/particles.md) · [PM2008M](sensors/pm2008m-uart.md) · [PMS5003](sensors/pms5003-uart.md) |
| Climate | [Temperature, humidity and gas](sensors/climate.md) |
| Motor | [Contacts and feedback](motors/contacts-and-feedback.md) · [Supervisor](../apps/purifier/motor-supervision.md) |
| Storage | [EEPROM access](storage/eeprom.md) · [RFID](storage/rfid.md) |
| Panel | [Buttons](inputs/buttons.md) · [Buzzer](inputs/buzzer.md) · [Gestures](../apps/purifier/controls.md) |
