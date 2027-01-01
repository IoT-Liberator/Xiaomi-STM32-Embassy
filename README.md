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

Start with a [product](mcu/products/) and follow its board to the processor.
The [3H](mcu/products/purifier/mb3/mod.rs) uses [AC-M6-B01](mcu/boards/purifier/ac_m6_b01.rs).
The [Elite](mcu/products/purifier/meb1/mod.rs) has a [provisional board ID](mcu/boards/purifier/meb1_board.rs).
Both [3C revisions](mcu/boards/purifier/three_c.rs) share a two-wire panel.
The [4 Lite](mcu/products/purifier/rmb1/mod.rs) drives a [three-wire panel](mcu/boards/purifier/rmb1_board.rs).

| What to trace | Where to start |
| --- | --- |
| Peripheral allocation | [Resource resolver](mcu/products/purifier/resources.rs) → [board adapter](mcu/boards/purifier-boards/src/lib.rs) |
| CPU frequency | Set `frequency` in the [board schematic](mcu/boards/purifier/ac_m6_b01.rs). The [processor](mcu/processors/stm32f412/mod.rs) selects the [clock tree](mcu/crates/bus-config/src/clock.rs) that derives the bus clocks. |
| OLED transfer rate | [Bus clocks](mcu/crates/bus-config/src/clock.rs), [pad limits](mcu/processors/stm32f412/mod.rs) and [device timing](mcu/crates/drivers/timing.rs) → [divider](mcu/crates/bus-config/src/spi.rs) → [SPI setup](mcu/boards/purifier-boards/src/board/pinout.rs) |
| Execution | [Buffered tasks](mcu/apps/purifier/src/runtime/mod.rs) or [cooperative polling](mcu/apps/purifier/src/runtime/cooperative/mod.rs) → [common control pass](mcu/crates/purifier-runtime/src/pass.rs) |
| Climate sensor | [3H I²C wiring](mcu/boards/purifier/ac_m6_b01.rs) → [firmware reader](mcu/apps/purifier/src/sensors/climate.rs) · [virtual routing](sim/cortexsim/assembly/topology/attachments.rs) → [responder](sim/cortexsim/assembly/i2c.rs) |
| Rear button to OLED | [Sequence](mcu/apps/purifier/src/ui/panel.rs) · [sample](mcu/apps/purifier/src/ui/keys/button.rs) → [release](mcu/crates/ui/src/keys/panel/release.rs) → [settings](mcu/crates/purifier-core/src/panel/effect.rs) → [panel](mcu/crates/ui/src/panel/product.rs) → [screen](mcu/crates/ui/src/panel/screen.rs) → [transfer](mcu/apps/purifier/src/ui/display.rs) |
| Motor control | [Factory speeds and airflow](mcu/products/purifier/mb3/motor.rs) → [unit calibration](mcu/products/purifier/calibration.rs) → [shared supervision](mcu/crates/purifier-core/src/motor.rs) |
| Door and tachometer | [Contact events](mcu/boards/purifier-boards/src/drivers/contacts/mod.rs) → [motor port](mcu/boards/purifier-boards/src/resources/motor.rs) → [interrupt adapter](mcu/apps/purifier/src/motor/interrupt.rs) · [Polled adapter](mcu/apps/purifier/src/motor/polled.rs) → [supervisor](mcu/crates/purifier-core/src/motor.rs) |
| Independent motor protection | Buffered [deadline timer](mcu/boards/purifier-boards/src/drivers/supervisor_timer.rs) and [hardware gate](mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs) · Cooperative [SysTick cutoff and watchdog](mcu/apps/purifier/src/runtime/cooperative/boot.rs) |
| EEPROM and RFID | [Restore settings](mcu/apps/purifier/src/storage/settings.rs) · [filter accounting](mcu/apps/purifier/src/filter/mod.rs) · [checkpoint sequence](mcu/apps/purifier/src/storage/filter_mirror.rs) → [verified readback](mcu/crates/purifier-storage/src/sync.rs) |
| MIIO 91:5 | [Request](mcu/apps/purifier/src/miio/mod.rs) → [buffered identity](mcu/apps/purifier/src/runtime/mod.rs) or [numeric GET](mcu/apps/purifier/src/miio/numeric/service91.rs) → [running version](mcu/crates/link-service/src/firmware_version.rs) and [build identifier](mcu/xtask/src/cargo.rs) |
| Update | [Signed package](mcu/xtask/src/package.rs) → [native image](mcu/xtask/src/purifier.rs) → [loader contract](mcu/loaders/purifier.rs) |
| Simulation | [Virtual boards](sim/cortexsim/assembly/) · [ESP32 co-simulation](sim/cortexsim/run-paired.sh) (radio, CortexSim and stock packer Git checkouts) · [defects](sim/cortexsim/defects/) · [injection runner](mcu/xtask/src/defects.rs) |

### Adding a purifier

| Goal | Files to change |
| --- | --- |
| Build on an existing board | A [product declaration](mcu/products/purifier/) and one [registry row](mcu/products/purifier/registry.rs). The [component trial](sim/cortexsim/component_trial.sh) checks this for both adapters. |
| Wire a different PCB | Also add its schematic, one [assembly row](mcu/boards/purifier/mod.rs) and its [Cargo feature](mcu/products/purifier/Cargo.toml). |
| Simulate it | The [virtual assembly](sim/cortexsim/assembly/topology/declarations.rs) uses the product registry and supports up to three GPIO keys and five indicator outputs. |
| Validate or distribute it | Supply [independent expectations](sim/cortexsim/wiring_reference.rs) and follow the [qualification checklist](docs/development/source-map.md#adding-a-purifier). |

[Apache 2.0](LICENSE) · [Inter font license](mcu/crates/ui/assets/LICENSE-OFL-copyright.txt) · [Display assets](docs/apps/purifier/oled.md)
