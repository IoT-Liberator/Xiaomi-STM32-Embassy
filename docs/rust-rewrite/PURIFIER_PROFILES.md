# Purifier controller profiles through P7

The workspace produces a 3H application. The other four products have executable
host profiles and ARM type checks. Each future application must select one board,
one product and its own image layout. None of the 3H linker, clock initialization,
flash access, update handoff or fault handlers is a default for other boards.

| Product | Model suffix | Embassy type check | Favorite levels | Manual | Auto inputs |
| --- | --- | --- | ---: | --- | --- |
| 3H | mb3 | STM32F412RE, TIM2 | 15 | 1–3 | PM2.5 |
| Elite | meb1 | STM32F412RE, TIM5 | 15 | 1–3 | PM2.5 and coarse index |
| 4 | mb5 | STM32F103RC, TIM5 | 12 | 1–3 | PM2.5 |
| 4 Pro | vb4 | STM32F103RC, TIM5 | 12 | 1–3 | PM2.5 and coarse index |
| Smartmi | za1 | STM32F103RE, TIM5 | 15 | absent | PM2.5 |

The last three probes use F103 peripheral descriptions on the Cortex-M4F target.
A successful probe establishes pin trait compatibility only. GD32 clocks, interrupt
vectors, Flash timing and I²C timing still need board-specific work. In particular
the za1 probe does not run a 120 MHz system or a 60 MHz peripheral bus.

## Boundaries

| Phase | Shared implementation | Kept local |
| --- | --- | --- |
| P0–P1 | Host regression cases, separate Cargo graphs per target, parametrized build tools | 3H startup, linker, slot header, packer and optional runner |
| P2 | [Runtime](../../mcu/crates/purifier-runtime/src/lib.rs) selects wakeups, expires readings and consumes current and sticky supervisor levels. Clock and nominal RPM cycles expose typed effects. | The application drains the mailboxes even on UART wakeups, restores settings, publishes outputs and coordinates boot health. [The 3H adapter](../../mcu/apps/app-3h/src/control/mb3.rs) owns the v17 settings mapping. |
| P3 | [Speed profiles](../../mcu/crates/profiles/src/lib.rs) own reference RPM, active length, optional Manual and available CADR data. The controller validates requests and restored tables. | Calibrated 3H clock tables and the v17 curve remain active on 3H. |
| P4 | [Profiles](../../mcu/crates/profiles/src/wire.rs) bind identity, property and event addresses to the MIIO session. The negotiated extension remains service 91. Pairing QR encoding is display independent. | [The v17 property cache](../../mcu/crates/miio-device/src/mb3.rs), EEPROM setters and 3H actions retain their wire conventions. |
| P5 | The [motor loop](../../mcu/crates/purifier-core/src/motor.rs) applies supervision before output. Timer encodings, feedback edges and polarity live in [product data](../../mcu/crates/profiles/src/motor.rs). | Electrical stop, gated timer, priorities, fault handlers, interrupt ownership and physical pin state belong to the board and application. |
| P6 | [Sensor services](../../mcu/crates/purifier-sensors/src) share PM reception, climate polling, bus ownership, tag reconciliation, storage and filter accounting. SHT3x and SHT4x share Sensirion CRC. | Sensor selection, timing, power and calibration policy are local. Only eeprom-3h understands v17 cells and markers. |
| P7 | [Panel service](../../mcu/crates/panel-service/README.md), shared UI, one 6,144-byte grayscale framebuffer, SSD1327 and SSD1320 transports, key events, buzzer and indicator scheduling | Pin polarity, physical key mapping, decoded gesture meanings and board-specific display initialization remain separate. |

## Using the shared code

* The existing 3H entry points are `Front::new`, `Controller::new` and
  `purifier_runtime::Cycle`. The app takes its EEPROM snapshot before allowing
  demand. The independent motor supervisor remains active when thread mode stalls.
* For another product use `Front::for_product` with a
  `purifier_profiles::wire::Product`. This constructs the link and controller
  together. Drive `NominalCycle` with timestamped readings. An absent request
  means stop. The supervisor and timer adapter receive nominal RPM without
  reconstructing an RPM value from a rounded integer frequency.
* The same `2:4 = 1, 2:5 = 3` batch selects Manual level 1 on 3H, Sleep
  with preset 3 on Elite, 4 and 4 Pro, and produces two errors on Smartmi.
  The two 4 Pro Favorite addresses share one controller field. Reports compare
  the fields actually offered by each product. A Smartmi tach reading above
  3,000 RPM is unavailable. A unitless coarse index never becomes PM10 mass.
* The new mappings cover shared controls, measurements, actions and events.
  Model-specific auxiliary outputs, Smartmi TVOC processing and gesture UART,
  additional EEPROM layouts and deployment formats remain board integration
  work. The link does not issue automatic OTA enable commands.
* [H42 calibration](DRIVER_PMS.md) is deliberately unchanged. Synthetic raw
  values 75 and 300 produce 44 and 160 with the Rust path, and 47 and 215
  with the reference parser. Both sets have regression cases.

## Reproduction

Run these commands from `mcu/` in separate Cargo invocations.

```sh
cargo xtask fmt --check
cargo xtask lint
cargo xtask test
for model in mb3 meb1 mb5 vb4 za1; do
    cargo xtask check-board --board "$model"
done
cargo xtask build --release
cargo xtask size
cargo xtask pack
cargo xtask faults
cargo xtask sim
```

[Renode](../../sim/renode/README.md) runs 3H locally. The SSD1320 driver uses
a simulated transport in host tests. Set `AP3H_EVIDENCE_DIR` to an existing
private bundle for the optional EEPROM and stock bootloader checks. Run
`cargo test -p eeprom-3h --test captured_image -- --nocapture` to distinguish
a missing capture from a successful comparison. No capture is included.

### Recorded 3H builds

Measured with Rust 1.99.1, the locked workspace and the default release features.
The baseline is the public firmware before the refactor. The P1 packed image was
byte-identical to it.

| Revision | Host test passes | Application flash | Packed slot | Slot CRC32 |
| --- | ---: | ---: | ---: | --- |
| 015e96a | 403 | 175,436 B | 176,016 B | `0x0b36f9d1` |
| 19e00c0 | 462 | 185,568 B | 186,144 B | `0x8c6860ed` |

The host count includes the separate brake-feature invocation. The private
EEPROM cases were also run explicitly with the local capture. The application
has 19,232 bytes left in the 200 KiB release budget. Both the ordinary and
simulated brake ELF checks found 69 default, 9 bound and 19 zero external
vectors. Hardware qualification remains outstanding for every product.
