# Motor controller firmware: where it stands

The STM32 firmware of the 3H, in Rust with Embassy (`mcu/`). It runs on real purifiers, next to
this project's ESP32 firmware and next to the stock one. The plan it was built from is
[SITE_PLAN.md](SITE_PLAN.md); why things are as they are is in
[DECISIONS.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/DECISIONS.md).

## The parts

| Part | What it does | State |
|---|---|---|
| `apps/app-3h` | The application: supervisor, fan and tachometer, door, filter, sensors, screen, touch keys, buzzer, AQI light, host link | Done; runs on the purifier |
| `crates/purifier-core` | Hardware-independent control: modes, speed, clamps, the safety supervisor that stops the fan on every fault | Done |
| `crates/drivers` | The chips: CLRC663 (the filter's RFID reader), the 24-series EEPROM, the PMS particle sensor, SHT3x (temperature and humidity), SSD1327 (the screen) | Done |
| `crates/eeprom-3h` | The settings EEPROM as the stock firmware v17 lays it out, byte for byte, so the stock firmware can come back | Done |
| `crates/miio-device` | The device side of the MIIO serial protocol the ESP32 speaks | Done |
| `crates/link-service` | The host link: MIIO plus this project's service 91 ([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md)) | Done |
| `crates/ui-3h` | The screen: fonts, the Matter QR code and pairing code, the update screen; the touch keys | Done |
| `crates/slot-image` | Checks and seals images in the stock bootloader's slot format | Done |
| `apps/boot-3h` | A bootloader of our own (option B of [SITE_PLAN.md](SITE_PLAN.md)) | Not used: the stock bootloader stays ([STOCK_BOOTLOADER.md](STOCK_BOOTLOADER.md)) |

## Updates

The MCU is updated the stock way: `update_fw`, the stock bootloader, XMODEM. That works from the
stock ESP32 firmware and from this project's. Both directions work on a real unit: stock v17 to
this firmware, this firmware to a newer build, and back to stock v17
([MCU_UPDATE.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md)).

## How it is checked

Every change runs on the host (`cargo test`), in the Renode simulator against models of the board
([SIMULATION.md](SIMULATION.md), [CI.md](CI.md)), with mutants of the safety code that the tests
must catch, and against an emulation of the stock bootloader
([END_TO_END_SIMULATION.md](END_TO_END_SIMULATION.md)).

## Open

- The ESP32 loses a few UART bytes from the MCU while it downloads a large image; the link
  recovers and the update completes.
