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

## Run the paired tests

The [companion repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns `sim/cortexsim/`, `sim/e2e/`, the ESP32 application, host build, ESP32 image fixtures
and launchers. It records the tested MCU revision in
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

`run-paired.sh` and `run-curve.sh` there take the model and the ESP32 build.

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
