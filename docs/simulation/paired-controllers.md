# Two-processor simulation

These tests join the ESP32 firmware to the controller firmware over the serial line.
The [companion repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/cortexsim/README.md)
owns the paired tests for the five OLED profiles. The [3C and 4 Lite
scenarios](../../sim/cortexsim/tests/segmented.rs) in this repository use a
synthetic UART peer. They cannot establish ESP32 or Matter interoperability.

| What | 3H | Elite, 4, 4 Pro, Smartmi |
| --- | --- | --- |
| Update, interruption and return to the original application | yes | — |
| Readings, settings and commands | yes | yes |
| [AutoCurve](../apps/purifier/auto-curve.md), with a restart of the controller | yes | yes |
| Hang, two restarts and the final stop | yes | yes |
| Filter with a tag | — | yes |
| Air treatment | — | Ionizer on 4 and 4 Pro, plasma and UV on Elite. Smartmi has neither. |

This repository tests the [update of the other four](../firmware/update-entry.md) with the
controller alone.

## Update of the 3H

Two setups use the same CortexSim board, with different implementations on the Wi-Fi
side.

| Setup | Wi-Fi side | MCU side | What the test exercises |
| --- | --- | --- | --- |
| [Host sender](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/cortexsim/README.md) | The companion's C sender compiled for the host | [CortexSim and stand-ins](../../sim/standin/README.md) | UART timing, handoff, transfer, copy, interruption and recovery |
| [esp-emu](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/cortexsim/README.md) | ESP32 application in an emulated chip | The same CortexSim board | Boot of both processors, MIIO LAN requests, download, signature rejection and MCU update |

Both run the compiled Rust 3H application. The original bootloader and
stock application are represented by [behavioral stand-ins](../../sim/standin/README.md).
Separately, [the CortexSim loader suite](../../sim/stock-bootloader/README.md) can run the
original bootloader with a local capture to check its behavior against
the model.

## Start the board server

Build the appliance registry in the STM32 checkout. This requires the
[firmware toolchain](../validation/README.md) and `jq` for the probe test.
The MCU application itself does not link the simulator.

```sh
sim/cortexsim/build-server.sh sim/cortexsim/target
sim/cortexsim/test-server.sh
cd sim/cortexsim/target/release
cat boards.json
printf '%s\n' '{"op":"hello"}' '{"op":"quit"}' | ./ambassador-cosim
```

[The server](../../sim/cortexsim/runner/server.rs) uses CortexSim's
[protocol 1](https://github.com/IoT-Liberator/CortexSim/blob/a2e2691c578e735b02f9d3115fd5b36b555decda/docs/COSIM.md)
over standard input and output, one JSON request and reply per line.
`hello` returns the board names and the address of each vector table. The
[board list](../../sim/cortexsim/runner/mod.rs) in `boards.json`
has schema version 1 and numeric `app_vectors`, `link_uart` and `pm_uart`
per entry. `mb3` identifies the 3H. A client comparing older servers can
negotiate `3h` when that is the only name offered. `mb5a` is a reference
assembly without a firmware target.

For a local comparison, set `CORTEXSIM_ROOT` to a clean checkout of the
[locked revision](../../sim/cortexsim/Cargo.toml) and pass a separate
output directory to the build script. The application, simulation and
reference runs can then reuse identical firmware bytes.

A client selects a board with `open` and loads an ELF or addressed binary.
Use the returned `link_uart` for the host. The assembly supplies its initial EEPROM state, including any synthetic marker declared for that profile. Only request `eeprom_blank` or `eeprom_write` if the test
requires a different starting state. Advance virtual time with `run` and
retain UART timestamps across each step. An application started without its
loader halts on a reset by default. A [power cut](../../sim/cortexsim/runner/mod.rs)
restarts the MCU, resets the attached climate, gas and segment display
models where present, and preserves committed EEPROM bytes. The [server tests](../../sim/cortexsim/tests/cosim_server.rs)
exercise these contracts. The [Rust update tests](../../sim/cortexsim/tests/cosim_update/README.md)
also need a companion sender, stand-ins and a signed development package.

## Run the paired tests

For a companion checkout that supports the assembly registry, run this
from the STM32 repository root. Supply the ESP32 checkout, the CortexSim
checkout from the lockfile and the firmware fixture checkout at the
companion's `mcu-revision.txt`. This third checkout provides the image
fixtures and historical packer imported by the companion test host.
The STM32 checkout supplies the separate current stand-in build.

```sh
sim/cortexsim/run-paired.sh ../Xiaomi-ESP32-Matter ../CortexSim ../stm32-fixtures
```

The [launcher](../../sim/cortexsim/run-paired.sh) selects this checkout for
the application, assemblies and [loader stand-ins](../../sim/standin/README.md).
Use a companion launcher with `MCU_STANDIN_ROOT` support so it builds the
receiver that drains its final UART acknowledgement before reset. Keep
`MCU_ROOT` on the companion's fixture revision. The script passes the
assembly and CortexSim revisions to the ESP32 host launcher. That launcher builds the test sender and calls
[build-server.sh](../../sim/cortexsim/build-server.sh) with its own output
directory. For the 3H, the `mb3` entry in `release/boards.json` reports
`link_uart=1` and `pm_uart=6`. The companion creates a temporary signing
key for the simulation. No production key or real radio is involved.

### Running from the companion checkout

The [companion repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns its `sim/cortexsim/` and `sim/e2e/` launchers, the ESP32 application,
host build and ESP32 image fixtures. It records the tested MCU revision in
[`mcu-revision.txt`](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/mcu-revision.txt).
Compare that revision with the MCU checkout before interpreting results.
See [local setup](../validation/README.md#esp32-sender-and-esp-emu) for the
two-checkout layout.

Run the appropriate launcher **in the ESP32 checkout** after following
[the companion setup instructions](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/cortexsim/README.md).

```sh
export MCU_ROOT="$(cd ../Xiaomi-STM32-Embassy && pwd)"
./sim/cortexsim/run.sh
./sim/cortexsim/run-emu.sh
```

The companion also provides model-specific launchers for paired application
and curve tests. The STM32 launcher above wraps the 3H host update suite.

The standalone `cargo xtask sim` runs the [local MCU scenarios](../../sim/cortexsim/README.md).
It does not build the companion or run these launchers.

## Serial timing and image handoff

The simulated 3H runs a bootloader, application, fan, settings and sensors.
The [companion bridge](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/tree/main/sim/cortexsim) exchanges UART bytes and
virtual time. Normal traffic advances in 20 ms steps. During a transfer
the step drops to 2 ms. In the esp-emu setup the companion adapter grants
the ESP32 the same interval on its simulation clock.

1. The MCU polls with `get_down`. [Update entry](../firmware/update-entry.md) stops
   normal traffic, removes fan demand and hands control to the loader.
2. The loader polls the sender, receives an [image](../firmware/image-formats.md) into
   staging and restarts. On the next boot it copies a valid, different
   staging image to the primary slot and starts it.
3. The sender checks which application now responds. The Rust application
   reports the running image length and checksum through `91:4` and its
   compiled version and build through `91:5`. The sender can compare both
   replies with the offered package. See [firmware identity](../protocols/service-91/README.md#faults-and-identity).
   A return to v17 requires a separate backup. Staging is reused during transfer.

The host scenarios cover upgrade,
downgrade, a round trip without a power cycle, a signing-key mismatch,
an MCU power cut during transfer or copy, and an ESP32 restart during
transfer. The esp-emu scenarios
also check that both applications boot and talk on the UART. The
copy-interruption case belongs to the host suite.

## Limits

The esp-emu fixture uses a synthetic identity, generated test keys and a
test flash layout. The single-slot test configuration keeps diagnostic
logging and is unsuitable for delivery. Testing the ESP32's own trial
boot, confirmation and rollback requires a two-slot configuration.
See [ESP32 boot health](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/BOOT_HEALTH.md).

A transfer through the simulated network does not exercise Matter
commissioning. The stand-ins model the [documented loader behavior](../firmware/bootloaders.md).
A power cut during an erase leaves a chosen, not a measured, state. [Model limitations](README.md) also apply to clocks,
interrupts and physical motor behavior.
