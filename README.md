# Xiaomi-STM32-Embassy

Rust firmware for the controllers inside Xiaomi and Smartmi appliances.
On air purifiers the MCU reads the sensors, regulates the fan and drives
the panel. Auto works without Wi-Fi. The separate [ESP32 firmware](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
handles networking and Matter.

[**Walk through the display**](docs/UI_GALLERY.md) · [Compare with Xiaomi](docs/UI_COMPARISON.md) · [Documentation](docs/README.md) · [Release notes](CHANGELOG.md)

![Auto at 12 micrograms per cubic meter](sim/golden/ui/main_pm12.png)
![External sensor controlling Auto](sim/golden/ui/binding_coarse.png)
![Remaining filter life](sim/golden/ui/filter_79.png)

## Choose an appliance

| Appliance | Board IDs | Validation |
| --- | --- | --- |
| [3H and 4 Pro](docs/UI_GALLERY.md#explore-by-model) | `mb3`, `vb4` | [Runs on real units](docs/UNITS.md) |
| [Elite, 4 and Smartmi purifier](docs/UI_GALLERY.md#explore-by-model) | `meb1`, `mb5`, `za1` | [OLED simulation](sim/cortexsim/README.md) |
| [3C and 4 Lite](docs/PANEL_INPUT.md#3c-and-4-lite) | `mb4` or `mb4a` for 3C, `rmb1` for 4 Lite | [Segment display simulation](sim/cortexsim/firmware/segmented/README.md) |
| [Standing Fan 2, 2S and 3](docs/FAN.md) | `za3`, `za4`, `za5` | [Host and simulator only](docs/LOCAL_VALIDATION.md#smartmi-fans-and-humidifier) |
| [Evaporative Humidifier 2](docs/HUMIDIFIER.md) | `ca4` | [Host and simulator only](docs/LOCAL_VALIDATION.md#smartmi-fans-and-humidifier) |

**Installing on a device?** Check the [model and board revision](docs/PURIFIER_PROFILES.md)
and follow the [installation and recovery guide](docs/INSTALL_AND_RELEASE.md).
Only 3H and 4 Pro have qualifying hardware runs. Use a matching signed
release. Never flash an ELF or a development artifact. Fan and humidifier
builds have no installation path.

## Build a controller

Install Rust through rustup and put OpenSSL on your path. From the repository
root, build and simulate a 3H with these commands.

```sh
cd mcu
cargo install flip-link --version 0.1.12 --locked
export XTASK_LOCKED=1
cargo xtask test
cargo xtask build --board mb3
cargo xtask sim --board mb3
```

[Other build targets](docs/BUILD_TARGETS.md) · [Test instructions](docs/LOCAL_VALIDATION.md) · [Development artifacts](docs/CI.md)

## Read the code

- [Applications](mcu/apps/) contain the [purifier firmware](mcu/apps/purifier/) and simulation libraries for the [fan](mcu/apps/fan/) and [humidifier](mcu/apps/humidifier/).
- [Board definitions](mcu/boards/) map pins and peripherals. The [purifier registry](mcu/crates/purifier-models/src/lib.rs) selects each build.
- Follow [particle readings](mcu/crates/drivers/pms/src/driver.rs) through [Auto and the RPM ramp](mcu/crates/purifier-runtime/src/curve_run.rs) to [motor control](mcu/apps/purifier/src/motor/mod.rs).
- The [controller](mcu/crates/purifier-core/src/controller.rs) reconciles [MIIO requests](mcu/apps/purifier/src/miio/mod.rs) and [saved preferences](mcu/apps/purifier/src/storage/mod.rs). See the [architecture](docs/ARCHITECTURE.md) and [source map](docs/SOURCE_MAP.md).
- [CortexSim](sim/cortexsim/) tests the firmware, including [update handover](mcu/apps/purifier/src/runtime/update.rs) and [receiver scenarios](sim/cortexsim/tests/update/main.rs). [Tools](tools/) include the sensor diagnostic client. [Reference comparisons](sim/comparison/) check behavior against original firmware.

[Apache 2.0](LICENSE) · [Inter font license](mcu/crates/ui/assets/LICENSE-OFL-copyright.txt) · [Display assets](docs/UI_OLED.md)
