# Installing controller firmware

**An interrupted update can leave the appliance without a running
controller.** Preserve the [original application](recovery.md) before
enabling automatic updates or installing a project image. The ESP32
cannot read an original application back from the MCU.

| Product | Installation status |
| --- | --- |
| Mi Air Purifier 3H (`mb3`), Xiaomi Smart Air Purifier 4 Pro (`vb4`) | Eligible only with a matching [unit run](../validation/units.md#files-for-a-release) and approved release |
| Elite (`meb1`), 4 (`mb5`), Smartmi (`za1`) | Simulated update paths only. Keep the original MCU firmware. |
| 3C (`mb4`, `mb4a`), 4 Lite (`rmb1`) | Simulation only. The applications reject update requests. Loader, backup and recovery remain unqualified. |

The [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
downloads and verifies a signed MCU package, then sends the native image
over the serial link. Use the signed file for the exact product.
[Unsigned development artifacts](../development/build-targets.md#outputs)
and ELF files are excluded from installation.

## Radio migration

For the unified ESP32 0.9.4 build (9004), update the **radio first** to
0.9.5 (9005) through authenticated ESP32 OTA. This route assumes a compatible
unified image and a trusted OTA signer. It preserves the MCU application
and backup slots during the radio update. The new radio must also trust
the project's MCU signing key. These two keys serve different purposes.

The paired simulation exercised a direct radio upgrade with the existing
trust configuration. It required no intermediate MCU image. This result
does not establish which radio or trust configuration is installed on
any particular unit. [Earlier device runs](../validation/units.md)
apply only to the builds named there.

| Radio | MSIG v1, including 0.9.4 | MSIG v2 |
| --- | --- | --- |
| 0.9.4 | Existing automatic channel and explicit install | Rejected |
| 0.9.5 | Explicit install with a verified digest or previously stored verified package | Dedicated automatic channel and explicit install |

The two distribution paths are separate. Never replace an existing v1
file with v2 under the same URL.

- v1 only uses `/stm32/v<version>/<id>.signed.bin`.
- v2 only uses `/stm32/msig-v2/v<version>/<id>.signed.bin`.

For example, the 3H v2 path for 0.9.5 is
`/stm32/msig-v2/v0.9.5/mb3.signed.bin`. This is a naming rule.
Availability depends on an approved release. The v2 automatic path
also requires v2 for a cached package.

## Automatic updates

The companion can start an MCU update after at least 60 seconds of
eligibility. It needs a Wi-Fi address and a recognised original controller
or an older project version. Pairing, trial verification and other
updates defer the job. The automatic path can proceed **without a backup**.

The target compares numeric versions. A running MCU at 0.9.5 already
meets a 0.9.5 target, even if its build differs. To replace it deliberately
with another build of the same version, use an explicit authenticated
installation. Check the [backup and recovery limits](recovery.md) first.

## Manual installation over the LAN

1. Confirm the product and signed package with the
   [verification procedure](signing.md#verify-an-existing-package-offline).
   Use the SHA-256 of the entire signed file for the download.
2. With the companion idle, check `mcu.get_update` for the
   [stored original](recovery.md#keep-the-original). The default manual
   installation requires it.
3. Make the signed package available from the local network. Use an
   authenticated MIIO client to call `miIO.ota`. The following example
   shows the parameter object for 4 Pro. Replace the host and digest.

```json
{
  "mcu_kind": "app",
  "mcu_url": "http://<local-host>:8000/vb4.signed.bin",
  "file_sha256": "<SHA-256 of vb4.signed.bin>",
  "install": 1
}
```

Set `install` to `0` for storage only. For a previously verified package,
call `mcu.install` with `{"image":"app"}`. Keep authentication material
out of examples, logs and command arguments. Keep the appliance powered
throughout the transfer and restart. The fan stops during installation.

## Confirm the restart

An `["ok"]` reply means the job started. Follow `miIO.get_ota_state`
and `miIO.get_ota_progress`, then read `mcu.get_update` after the job
finishes. While `state` is `installing`, the result may still describe a
previous job. A completed transfer can reach 100% before boot confirmation.

For an installed project image, look for **`result=0` and `boot=4`**.
The 0.9.5 radio requires both [identity readings](../protocols/service-91/README.md#faults-and-identity)
from the same armed session.

- `91:4` must match the [installed length and CRC](image-formats.md#signed-files).
- `91:5` must match the signed version and build, including a zero development
  build. From 0.9.5 the MCU reports its compiled identity. Earlier 3H
  software could read that version from its slot metadata.

Check normal power, mode and sensor reports separately. For any missing or
contradictory result, consult [recovery](recovery.md#interpret-the-result)
and the [receiver for the selected product](update-entry.md).
