# Xiaomi-STM32-Embassy

Rust firmware for the controllers inside Xiaomi and Smartmi appliances.
On air purifiers the MCU reads the sensors, regulates the fan and drives
the panel. Auto works without Wi-Fi. The separate [ESP32 firmware](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
handles networking and Matter.

[**Walk through the display**](docs/gallery/walkthrough/README.md) · [Compare with Xiaomi](docs/gallery/comparison/README.md) · [Documentation](docs/README.md) · [Release notes](CHANGELOG.md)

![Auto at 12 micrograms per cubic meter](sim/golden/ui/main_pm12.png)
![External sensor controlling Auto](sim/golden/ui/binding_coarse.png)
![Remaining filter life](sim/golden/ui/filter_79.png)

## Choose an appliance

| Appliance | Product selectors | Evidence |
| --- | --- | --- |
| 3H and 4 Pro | [mb3](docs/products/purifier/mb3.md) · [vb4](docs/products/purifier/vb4.md) | [Recorded unit runs](docs/validation/units.md) |
| Elite, 4 and Smartmi purifier | [meb1](docs/products/purifier/meb1.md) · [mb5](docs/products/purifier/mb5.md) · [za1](docs/products/purifier/za1.md) | [OLED simulation](sim/cortexsim/README.md) |
| 3C and 4 Lite | 3C [mb4](docs/products/purifier/mb4.md) or [mb4a](docs/products/purifier/mb4a.md) · 4 Lite [rmb1](docs/products/purifier/rmb1.md) | [Segment display simulation](sim/cortexsim/firmware/segmented/README.md) |
| Standing Fan 2, 2S and 3 | [za3](docs/products/fan/za3.md) · [za4](docs/products/fan/za4.md) · [za5](docs/products/fan/za5.md) | [Host and simulator only](docs/apps/fan/README.md) |
| Evaporative Humidifier 2 | [ca4](docs/products/humidifier/ca4.md) | [Host and simulator only](docs/apps/humidifier/README.md) |

**Installing on a device?** Check the [model and board revision](docs/products/purifier/README.md)
and read the [installation](docs/firmware/installation.md) and [recovery](docs/firmware/recovery.md) guides.
Only 3H and 4 Pro have qualifying hardware runs. Use a matching signed
release. Never flash an ELF or a development artifact. Fan and humidifier
builds have no installation path.

## Build a controller

Install Rust through rustup and put OpenSSL on your path. From the repository
root, select a purifier from the table above. This example uses the 4 Pro.

```sh
cd mcu
cargo install flip-link --version 0.1.12 --locked
export XTASK_LOCKED=1
product=vb4
cargo xtask inspect --product "$product" --explain
cargo xtask test
cargo xtask build --board "$product"
cargo xtask sim --board "$product"
```

[Other build targets](docs/development/build-targets.md) · [Test instructions](docs/validation/README.md) · [Development artifacts](docs/development/ci.md)

## Read the code

Browse the [product declarations](mcu/products/). Follow the
[3H product](mcu/products/purifier/mb3/mod.rs) to its [AC-M6-B01 wiring](mcu/boards/purifier/ac_m6_b01.rs)
or the [Elite product](mcu/products/purifier/meb1/mod.rs) to its [board wiring](mcu/boards/purifier/meb1_board.rs).
The [3C schematic](mcu/boards/purifier/three_c.rs) has two key layouts,
[mb4](mcu/products/purifier/mb4/mod.rs) and [mb4a](mcu/products/purifier/mb4a/mod.rs).
The [4 Lite](mcu/boards/purifier/rmb1_board.rs) has its own three-wire panel. The
[resource resolver](mcu/products/purifier/resources.rs) assigns pins, timers, DMA and interrupts.
The [board adapter](mcu/boards/purifier-boards/src/lib.rs) turns wiring,
[device timing](mcu/crates/drivers/timing.rs) and [bus clocks](mcu/crates/bus-config/src/clock.rs)
into working peripherals. The [OLED SPI setup](mcu/boards/purifier-boards/src/board/pinout.rs)
uses the [divider](mcu/crates/bus-config/src/spi.rs) derived from the bus, pin and display limits. Follow a key press
through the [panel](mcu/apps/purifier/src/ui/panel.rs) to the OLED.

The [motor loop](mcu/crates/purifier-core/src/motor.rs) has
[interrupt and polling adapters](mcu/apps/purifier/src/motor/) for independent protection.
See the [4 Lite declaration](mcu/products/purifier/rmb1/mod.rs) for cooperative execution
and the [architecture](docs/architecture/README.md) for shared behavior.
To build another purifier from existing parts, add its declaration and one
[registry row](mcu/products/purifier/registry.rs). Review [simulation, CI and distribution](docs/development/source-map.md#adding-a-purifier) separately.
[MIIO requests](mcu/apps/purifier/src/miio/mod.rs) expose the
[running version](mcu/crates/link-service/src/firmware_version.rs) at 91:5.
[Cargo tooling](mcu/xtask/src/cargo.rs) supplies the build identifier.
The [signed package verifier](mcu/xtask/src/package.rs) extracts the image
specified by the [native loader contract](mcu/loaders/purifier.rs).

[Restore settings](mcu/apps/purifier/src/storage/settings.rs) · [Filter checkpoints](mcu/apps/purifier/src/filter/mod.rs) · [EEPROM and RFID](mcu/apps/purifier/src/storage/mod.rs)

[Virtual boards](sim/cortexsim/assembly/) · [ESP32 co-simulation](sim/cortexsim/run-paired.sh) · [Defects](sim/cortexsim/defects/) · [Injection runner](mcu/xtask/src/defects.rs) · [Independent wiring checks](sim/cortexsim/wiring_reference.rs)

[Apache 2.0](LICENSE) · [Inter font license](mcu/crates/ui/assets/LICENSE-OFL-copyright.txt) · [Display assets](docs/apps/purifier/oled.md)
