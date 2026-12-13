# ESP32 build targets

An ESP32 image is built for one product model. Every image contains the MIIO UART. The model decides whether that image may also contain the MIIO extensions (service 91, [MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md)).

## Rule

MIIO UART is compiled into every image. The extensions are an optional add-on on top of MIIO, probed at run time with a read of 91:1, and only for a model whose MCU runs our firmware. That image is built with `CONFIG_MCU_MIIO_EXT=y`. An earlier binary link was replaced by the extensions on 2026-12-09.

Devices whose MCU keeps stock firmware speak the stock MIIO UART protocol. Their ESP32 image must not contain the MIIO extensions or any MCU-update code. `CONFIG_MCU_MIIO_EXT` stays off. The ESP32 never sends a line the stock MCU does not already understand.

The option is the bool `MCU_MIIO_EXT` in `main/Kconfig` (menu "MCU link"), default n. When it is off, `main/CMakeLists.txt` compiles none of the extension's sources, so nothing can link them by accident.

The MCU-update sender belongs to the MIIO side. It may be linked into a rust-MCU image, because that payload carries an MCU image, and the first STM32 update still goes over MIIO through the stock bootloader. It is not required. It must not be linked into a stock-MCU image. The sender, the MCU image store and the download are the sources `stm32_update_*`, compiled only with `CONFIG_MCU_MIIO_EXT` ([MCU_UPDATE.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md)); every one of their functions that other sources call starts with `stm32_update_`, so the check above sees them.

`tools/product_catalog.py` is the only list of models. It records the model id, the device class (`purifier`, `humidifier`, `fan`, `vacuum`), and `mcu_firmware` (`rust` or `stock`).

## Models

| Model | Class | MCU firmware |
|---|---|---|
| `zhimi.airpurifier.mb3` | purifier | rust |
| `zhimi.airpurifier.va1` | purifier | rust |
| `zhimi.airp.mb5` | purifier | rust |
| `zhimi.airp.mb5a` | purifier | rust |
| `zhimi.airp.vb4` | purifier | rust |
| `zhimi.airp.meb1` | purifier | rust |
| `zhimi.airpurifier.za1` | purifier | rust |
| `zhimi.humidifier.ca4` | humidifier | rust |
| `deerma.humidifier.jsq5` | humidifier | rust |
| `zhimi.airp.mb4a` | purifier | stock |
| `zhimi.airpurifier.mb4` | purifier | stock |
| `zhimi.airp.rmb1` | purifier | stock |
| `dmaker.fan.p18` | fan | stock |
| `dmaker.fan.1c` | fan | stock |
| `dmaker.fan.p33` | fan | stock |
| `mijia.vacuum.v2` | vacuum | stock |

`rust` means the MCU runs our firmware. The ESP32 image contains MIIO with the extensions. `stock` means the MCU keeps stock firmware. The ESP32 image contains MIIO and must not contain the extensions or MCU-update code.

`python3 tools/product_catalog.py list` prints the table. `show <model>` prints one row. `kconfig <model>` prints the sdkconfig line for that model:

- rust: `CONFIG_MCU_MIIO_EXT=y`
- stock: `# CONFIG_MCU_MIIO_EXT is not set`

`sdkconfig.defaults` does not set the option, so a build that adds no fragment leaves the codec out.

## Release check

A release build for a model must include that model's sdkconfig line before configure, then check the linked image.

```sh
python3 tools/product_catalog.py kconfig MODEL
python3 tools/check-mcu-link-symbols.py MODEL PATH
```

`PATH` is the GNU ld map, or an `nm` listing of the final ELF. The current image writes `build/airpurifier_3h_matter.map` and `build/airpurifier_3h_matter.elf`; `tools/build-firmware.sh` copies both to `build-matter/`. Pass the map, or an `nm` listing of the elf. The check reads symbol names only. A comment, a path, or an object-file name that happens to contain the text `miot_ext_` is not a symbol.

The command exits 0 when the image matches the model. It exits non-zero, and the release fails, when:

- the model is unknown, or the path cannot be read
- the image contains no symbol whose name starts with `miot_`
- any model contains a symbol whose name starts with `mlink_`
- a stock model contains any symbol whose name starts with `miot_ext_` or `stm32_update_`
- a rust model contains no symbol whose name starts with `miot_ext_`

A `stm32_update_` symbol is allowed on a rust model and is not required.

`tools/build-firmware.sh` does not call this check; CI runs it on the mb3 map (`.github/workflows/build.yml`). A release build has to run the two commands above for the model it is building.

## Application sources

`main/CMakeLists.txt` compiles the MIIO UART into every image: `miot_map_3h.c`, `miot_uart.c`, `miot_protocol.c`, `miot_lifecycle.c` and `mcu_link_miio.c`.

The stock image also compiles `mcu_link_miio.c`. That file forwards each call to the miot function the application used before. `app_main`, the Matter layer and the Xiaomi layer call `mcu_link_*`.

The rust image also compiles `miot_ext.c`, `mcu_port.c` and the Auto curve sources, and for MCU images `stm32_update_store.c`, `stm32_update_sender.c`, `stm32_update_fetch.cpp`, `stm32_update_job.cpp` and `stm32_update_link.c`. `mcu_port.c` owns the UART. `miot_uart.c` does not install a driver in that build. The UART number, pins and baud are the same constants in both. The catalog does not record pins or a baud rate.

`tools/check-mcu-link-symbols.py` requires a `miot_` symbol in every image. No image may contain a symbol whose name starts with `mlink_`. A stock image must contain no symbol whose name starts with `miot_ext_` or `stm32_update_`. A rust image must contain at least one `miot_ext_` symbol. A `stm32_update_` symbol is allowed there and is not required. `mcu_link_` is linked into both images and is not a checked prefix.

`matter_features.cpp` bounds the operational-state fault label. The six existing strings are unchanged for values 0 through 5. A larger index uses the word `fault`. The numeric fault value is not rewritten.
