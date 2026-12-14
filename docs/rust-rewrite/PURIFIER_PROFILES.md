# Purifier controller profiles through P12

Each build selects one board, one product and its image layout. The 3H
application owns its boot protocol and update handoff. The other four
targets share [one simulator application](../../mcu/apps/app-purifier/src/main.rs)
and a [host-testable control loop](../../mcu/apps/app-purifier/src/lib.rs).
Each has a distinct ELF. The 3H build stays the default.

| Product | Model suffix | Embassy peripheral definitions and time driver | Favorite levels | Manual | Auto inputs |
| --- | --- | --- | ---: | --- | --- |
| 3H | mb3 | STM32F412RE, TIM2 | 15 | 1–3 | PM2.5 |
| Elite | meb1 | STM32F412RE, TIM5 | 15 | 1–3 | PM2.5 and coarse index |
| 4 | mb5 | STM32F103RC, TIM5 | 12 | 1–3 | PM2.5 |
| 4 Pro | vb4 | STM32F103RC, TIM5 | 12 | 1–3 | PM2.5 and coarse index |
| Smartmi | za1 | STM32F103RE, TIM5 | 15 | absent | PM2.5 |

The last three builds use F103 peripheral descriptions on a Cortex-M4F
target. The [board adapter](../../mcu/boards/purifier-ports/PORTS.md) owns
GD32 clock programming, UART division, SPI rate and I²C timing. In particular
the HAL's internal clock table retains the bootstrap rate on 4 Pro and Smartmi.
A peripheral added to either port must use the effective frequencies.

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
| P8 | Elite connects the nominal RPM controller to H44, SHT4x, CKS05T and SSD1327. | Native F412 PLL, active-low TIM3 CH2, PA5 stop and consecutive single-byte settings |
| P9 | 4 introduces GD32 clock support and the common 4 family EEPROM layout. | HSE16 divided by two and multiplied by nine, TIM2 CH2 and a single Auto input |
| P10 | 4 Pro shares the 4 panel and settings, with two air inputs and two Favorite addresses. | Internal clock ×18, TIM4 CH3, shared EXTI and independent TIM3 deadline IRQ |
| P11 | Smartmi uses H44, SHT3x, compensated gas processing, gestures and the shared UI. | Internal clock ×30, 60 MHz APB1, SPI2 mode 3 with DMA1 channel 5, SSD1320 and gesture RX on USART1 |
| P12 | [Transfer code](../../mcu/crates/slot-image/src/product.rs) and [ELF inspection](../../mcu/xtask/src/product.rs) validate model-specific images. | The 3H slot, boot state, rollback and update writer remain isolated. |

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
* [Sensor input](../../mcu/crates/product-inputs/src) separates the secondary
  H44 word from the PM2.5 measurement. At PM2.5 of 20, Elite's byte 29
  changes the secondary index from 8 to 39 and Auto band from 0 to 4. The
  4 Pro chooses the higher band across 36 combinations. The 4 uses a
  provisional falling margin. Its transition timing still needs measurements.
* The 4 and 4 Pro start at their lowest speed for 500 ms. Without a tag,
  the highest Favorite request drops to 600 RPM. Index 6 means 1,450 RPM on
  4 and 1,280 on 4 Pro. Both contacts stop the motor. The lower door alone
  drives property `9:6` and event `9:3`. The top grille sends event `9:4`.
  On Elite the physical role of the single PA5 contact remains provisional.
* [Storage](../../mcu/apps/app-purifier/src/storage.rs) reads the mapped
  prefix twice and writes changed fields with separate read-back. The 4
  family expects `smartmi_air_va2`. Elite and Smartmi have no confirmed
  identity marker. Board selection determines the layout. A persistently
  unreadable write can leave later changes waiting. Smartmi stores gesture
  enable at `0x45` and checkpoints its 24-byte TVOC state at `0x2e0` on
  power-off in the simulator. Its child lock is volatile.
* The CLRC663 path selects a tag for presence only. Filter life, filter
  hours and the alternate Elite reader with FIFO `0x09` are unavailable
  on the new boards. The simulator tests cover the absent-reader case.
  UV, plasma and ionization are logical settings only. Tones and indicators
  stay idle. The UI uses shared artwork and local button policies.
* Only 4 Pro has an independent deadline IRQ among the four new boards.
  Masked interrupts, power stages, real fan feedback, sensor calibration,
  filter hardware and physical clock stability remain unqualified.
* [H42 calibration](DRIVER_PMS.md) is deliberately unchanged. Synthetic raw
  values 75 and 300 produce 44 and 160 with the Rust path, and 47 and 215
  with the reference parser. Both sets have regression cases.

## Images and boot addresses

| Build | File vector offset | Vector address | Transfer |
| --- | ---: | --- | --- |
| 3H | 512 | `0x0800c200` | 208 KiB slot, runtime table at `0x0800c400` |
| Elite | 8 | `0x08008000` | Payload CRC, payload length, payload and outer CRC |
| 4 and 4 Pro | 0 | `0x08008000` | 227,330 bytes including padding, sum, XOR and CRC |
| Smartmi | 0 | `0x08002000` | 236,695 bytes with the same checksum primitives |

The address `0x08008000` holds the 3H update flag. Writing it on Elite,
4 or 4 Pro would overwrite the first vector. Their simulated update
request enters a stopped, silent hold until reset. The simulator checks
the packed payload by starting it directly at its own vector address.
The transfer sizes describe the observed envelopes. They establish no
writable region, signature acceptance or recovery behavior on hardware.
The 4 and 4 Pro transfer envelopes are identical. The ELF model symbol
lets the packer reject a cross-board build before extracting segments.

The local tests use a serial peer in place of the ESP32. The 3H companion
rejects other model identities. Testing a pair of executable firmware
images on each new board requires corresponding ESP32 product adapters.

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
for model in meb1 mb5 vb4 za1; do
    cargo xtask lint --board "$model"
    cargo xtask pack --board "$model"
    cargo xtask verify --board "$model" "target/pack/$model.sim.bin"
    cargo xtask sim --board "$model"
done
```

[Renode](../../sim/renode/README.md) runs locally. The SSD1320 host test compares
all 25 startup transfers including the 6,144-byte black frame. The Renode
test checks the command prefix, DMA completion and display data. Set `AP3H_EVIDENCE_DIR` to an existing
private bundle for the optional EEPROM and stock bootloader checks. Run
`cargo test -p eeprom-3h --test captured_image -- --nocapture` to distinguish
a missing capture from a successful comparison. No capture is included.

### Recorded simulator builds

Release measurements for `e4b307c` using the pinned toolchain. Static RAM
counts `.data`, `.bss` and `.uninit`. It excludes peak stack use.

| Product | ELF flash bytes | Static RAM bytes | Packed transfer bytes |
| --- | ---: | ---: | ---: |
| Elite | 138,072 | 14,488 | 138,084 |
| 4 | 136,712 | 14,208 | 227,330 |
| 4 Pro | 137,520 | 14,208 | 227,330 |
| Smartmi | 141,052 | 15,580 | 236,695 |

### Recorded 3H builds

Measured with Rust 1.99.1, the locked workspace and the default release features.
The baseline is the public firmware before the refactor. The P1 packed image was
byte-identical to it.

| Revision | Host test passes | Application flash | Packed slot | Slot CRC32 |
| --- | ---: | ---: | ---: | --- |
| 015e96a | 403 | 175,436 B | 176,016 B | `0x0b36f9d1` |
| 19e00c0 | 462 | 185,568 B | 186,144 B | `0x8c6860ed` |
| e4b307c | 506 | 185,568 B | 186,144 B | `0xfefed309` |

The P12 release preserves the P7 executable instructions, vector tables
and initialized data. Eight source line numbers in Rust panic locations
changed in read-only data, changing the slot CRC.

The host count includes the separate brake-feature invocation. The private
EEPROM cases were also run explicitly with the local capture. The application
has 19,232 bytes left in the 200 KiB release budget. Both the ordinary and
simulated brake ELF checks found 69 default, 9 bound and 19 zero external
vectors. Hardware qualification remains outstanding for every product.
