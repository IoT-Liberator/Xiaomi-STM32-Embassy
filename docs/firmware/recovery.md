# Recovering the original controller application

The [companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter) can
send a verified original application back to an eligible MCU. It cannot
read out a missing original or recover it from an old staging area.
[Installation eligibility](installation.md) also governs this procedure.
The earlier [3H and 4 Pro unit runs](../validation/units.md) establish
only the recovery paths actually tried.

## Keep the original

Preserve an independent, lawfully obtained copy for the exact product
before the first update. Use the original **application file** in its
[native format](image-formats.md). A full flash dump may include a
bootloader and private data. Never submit one as an application.

With the companion idle, `mcu.get_update` reports the verified lengths
of `app`, `stock` and `eeprom` in bytes. Zero means no verified record for
that slot. To store the original application without installing it,
call `miIO.ota` from an authenticated LAN client with this parameter object.

```json
{
  "mcu_kind": "stock",
  "mcu_url": "http://<local-host>:8000/<matching-original-file>",
  "file_sha256": "<SHA-256 of the original application file>",
  "install": 0
}
```

The original has no project signature. Its provenance rests on the
owner's backup. The digest binds the download to the chosen bytes.
Check the stored `stock` length when idle. Keep the independent copy
private and separate from the ESP32. Automatic project updates can
proceed without a stored original.

## Restore the application

With a verified stock record and an available receiver, use
`mcu.install` with `{"image":"stock"}`. Keep power connected. The
[receiver path](update-entry.md) is the same one used for a project
image. This restores the MCU application only. It leaves the ESP32
firmware installed and does not restore EEPROM contents. An EEPROM
backup is separate and cannot substitute for the original application.

## Interpret the result

Wait for the job to finish before reading `result` and `boot` from
`mcu.get_update`. The boot observer can wait up to 60 seconds per attempt.

| `boot` | Observation |
| ---: | --- |
| 0 | No completed transfer for this installation |
| 1 | Waiting for the MCU |
| 2 | No observed startup within the observation window |
| 3 | A controller answered without confirming the expected image |
| 4 | A project image met the [identity checks](installation.md#confirm-the-restart) |
| 5 | A contradictory identity, failed project extension probe or project application still responding after a stock restore |

For a stock restore, expect a successful job, `boot=3` and normal MIIO
reports. Original firmware provides no project build or image digest,
so the observer cannot prove byte-for-byte flash equality. For a project
installation, `boot=3` leaves the identity unconfirmed. A mismatch can
produce `boot=5` even after all transfer bytes were acknowledged.

## Interrupted transfers and failed starts

**3H.** [Staging](bootloaders.md#2-flash-map-as-the-bootloader-uses-it)
holds a pending update. It cannot serve as a rollback archive. If three
consecutive starts fail before the healthy mark, the fourth entry can
[return to the loader](boot-attempt.md) without a flash write. Reaching
that entry is essential. The simulator covers cuts between flash operations.
The outcome of an interrupted physical erase or program remains unknown.

**4 Pro.** The receiver has no separate rollback copy. A broken transfer
can leave the application unavailable. The companion records the pending
job and can resume after a restart. If a running application answers,
the companion checks its identity before sending anything else. A
recovered job can therefore finish without a new end-of-transfer
acknowledgement. The [page-mark path](update-entry.md#4-4-pro-and-smartmi)
after repeated failed starts and interrupted physical writes still need
hardware qualification.

**Other products.** The 4 and Smartmi page-mark paths have simulation
evidence only. The [Elite receiver](update-entry.md#elite) needs a running
application. Its loader's response to a completed staging write remains
unknown. Both 3C profiles and 4 Lite reject updates. Keep the original
MCU firmware on all of these products.
