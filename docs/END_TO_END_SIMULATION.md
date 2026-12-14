# Two-processor simulation for the 3H

These tests exercise the serial connection between the ESP32 and the
STM32 through an update, a reboot and a return to the original firmware
interface. The two test configurations use the same Renode board, with
different implementations on the Wi-Fi side.

| Setup | Wi-Fi side | MCU side | What the test exercises |
| --- | --- | --- | --- |
| [Host sender](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/e2e/README.md) | The companion's C sender compiled for the host | [Renode and stand-ins](../sim/renode/tests/e2e_update.robot) | UART timing, handoff, transfer, copy, interruption and recovery |
| [esp-emu](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/e2e/README.md#real-esp32-firmware-with-an-external-mcu) | ESP32 application in an emulated chip | The same Renode platform | Boot of both processors, MIIO LAN requests, download, signature rejection and MCU update |

Both run the compiled Rust 3H application. The original bootloader and
stock application are represented by [behavioral stand-ins](../sim/standin/README.md).
Separately, [Unicorn](../sim/stock-bootloader/README.md) can run the
original bootloader with a local capture to check its behavior against
the model. The real ESP32 companion expects the 3H identity. The
[other purifier tests](../sim/renode/tests/products.robot) exercise
a scripted MIIO host and have no installation path.

## Run the paired tests

The [companion repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns `sim/e2e/`, the ESP32 application, host build, ESP32 image fixtures
and launchers. It records the tested MCU revision in
[`mcu-revision.txt`](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/mcu-revision.txt).
Compare that revision with the MCU checkout before interpreting results.
See [local setup](LOCAL_VALIDATION.md#esp32-sender-and-esp-emu) for the
two-checkout layout.

Run the appropriate launcher **in the ESP32 checkout** after following
[the companion setup instructions](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/e2e/README.md).

```sh
export MCU_ROOT="$(cd ../Xiaomi-STM32-Embassy && pwd)"
./sim/e2e/run.sh
./sim/e2e/run-emu.sh
```

The standalone `cargo xtask sim` runs the [local MCU suites](../sim/renode/README.md).
It does not build the companion or run these launchers.

## Serial timing and image handoff

The [3H end-to-end platform](../sim/renode/platforms/ac-m6-b01-e2e.repl)
runs a bootloader, application, simulated fan, settings and sensors.
[The bridge](../sim/renode/tests/E2eUpdate.py) exchanges UART bytes and
virtual time. Normal traffic advances in 20 ms steps. During a transfer
the step drops to 2 ms. In the esp-emu setup the companion adapter grants
the ESP32 the same interval on its simulation clock.

1. The MCU polls with `get_down`. [Update entry](UPDATE_ENTRY.md) stops
   normal traffic, removes fan demand and hands control to the loader.
2. The loader polls the sender, receives an [image](IMAGE_FORMAT.md) into
   staging and restarts. On the next boot it copies a valid, different
   staging image to the primary slot and starts it.
3. The sender checks which application now responds. The Rust application
   can report the running header through [service 91](MIIO_EXTENSIONS.md#applicability).
   A return to v17 requires a separate backup. Staging is reused during transfer.

The [host suite](../sim/renode/tests/e2e_update.robot) covers upgrade,
downgrade, a round trip without a power cycle, a signing-key mismatch,
an MCU power cut during transfer or copy, and an ESP32 restart during
transfer. The [esp-emu suite](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/e2e/e2e_emu.robot)
also checks that both applications boot and talk on the UART. The
copy-interruption case belongs to the host suite.

## Limits

The esp-emu fixture uses a synthetic identity, generated test keys and a
test flash layout. The single-slot test configuration keeps diagnostic
logging and is unsuitable for delivery. Testing the ESP32's own trial
boot, confirmation and rollback requires a two-slot configuration.
See [ESP32 boot health](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/BOOT_HEALTH.md).

A transfer through the simulated network does not exercise Matter
commissioning. The stand-ins model the [documented loader behavior](STOCK_BOOTLOADER.md).
A power cut between flash operations does not represent a torn erase
or program. [Model limitations](SIMULATION.md) also apply to clocks,
interrupts and physical motor behavior.
