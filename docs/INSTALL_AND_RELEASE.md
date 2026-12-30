# Installation, restoration and release

The [release tool](../mcu/xtask/src/release.rs) accepts only 3H and 4 Pro
with a matching [unit run](UNITS.md). The other three OLED profiles have
simulated update paths only. The 3C and 4 Lite
[development transfers](BUILD_TARGETS.md#outputs) are unsigned CI artifacts.
Their bootloaders and recovery paths remain unqualified. They are excluded
from installer catalogs and releases.
Keep the original controller firmware on those devices.

The controller has no way to load a file by itself. The Wi-Fi processor sends it over
the serial link, and it needs the
[companion firmware](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter) for that.
This page follows a file from the build to the unit. The words used here are in the
[glossary](README.md#glossary).

**An update that fails can leave the purifier without controller firmware.** Read which
models have [taken a file on a real unit](UNITS.md) first, and what happens to each
[when a transfer breaks off](UPDATE_ENTRY.md#the-file-for-each-model).

## 1. Build and pack

From `mcu/`, for the board of the unit:

```sh
cargo xtask pack --board vb4
```

The command prints the path and SHA-256. Keep the board selector with
the file. The 4 and 4 Pro share the same [unsigned envelope](IMAGE_FORMAT.md).

## 2. Sign

The companion takes a file of this project only when it is signed with the key it was built with. The key
is ECDSA P-256. The private half stays outside every repository. Use the companion's [signing and verification commands](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/f5c303e8ed645d6a1528f5b4f8e1c9d0204f7062/docs/MCU_UPDATE.md)
from its checkout. For 4 Pro, give `sign` the packed `vb4.bin`, `--product vb4`,
`--key` and `--version`. Write the result to `vb4.signed.bin`. Run `verify`
on that file with `--public-key` set to the key trusted by the companion.
Compute the transfer digest over the signed file.

`--product` is `meb1`, `mb5`, `vb4` or `za1`. For the 3H leave it out.
Pass the version compiled into the application as `major.minor.patch+BUILD`.
The signing tool expects BUILD in decimal. Convert the first eight hexadecimal
digits of the commit used by [xtask](../mcu/xtask/src/cargo.rs) to that number.
A local xtask build from clean tracked sources also has that identifier.
Use zero for a development image built with tracked edits or without a revision.
A release requires the commit identifier. See the [signed header](IMAGE_FORMAT.md#signed-files).

A signing argument cannot set the running application's version. After a
restart, compare `91:5` with the signed metadata and `91:4` with the expected
[installed bytes](MIIO_EXTENSIONS.md). A mismatch leaves the update unconfirmed.

A companion that you build yourself can trust a key of your own. One from a release
trusts only the key of the releases.

## 3. Keep the original

The companion cannot read the original firmware out of the controller. If you want to be able
to go back, store a file of the original firmware for exactly this model in the companion before the first
installation. Asked over the network it refuses to install without one, unless told otherwise.

**An automatic MCU update can proceed without a backup.** On supported
models a release companion can request an available signed update about a
minute after startup. Preserve the matching original file before enabling
that path. The companion cannot recover a missing original from the MCU.

## 4. Install over the local network

The companion fetches the file by HTTP from a computer in the same network, when a client
that knows the unit's token asks it to with `miIO.ota`:

```json
{"mcu_url": "http://<your computer>:8000/vb4.signed.bin", "file_sha256": "<SHA-256 of the signed file>", "install": 1}
```

- `mcu_kind` `stock` with `install` 0 stores an original file.
- `mcu.install` with `{"image": "app"}` installs what is stored.
- `mcu.get_update` tells how it went. `result` 0 and `boot` 4 mean that the running
  program names the version that was sent.

During the transfer the purifier stands still, for about a minute. Do not unplug it. The
companion's [update page](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md)
has every parameter and every result.

What the controller does with the request is in [update entry](UPDATE_ENTRY.md).

## 5. Restore the original firmware

`mcu.install` with `{"image": "stock"}` sends the stored original file the same way. The
transfer restores the application only. It does not restore an EEPROM backup.
The original firmware does not identify a build. Check `boot` 3 and normal
MIIO operation. This cannot prove a byte-for-byte match in flash.

After three counted starts without a healthy mark, 3H, 4, 4 Pro and Smartmi
[request loader recovery](FAULT_STOP.md). This requires reaching the startup
code. Loader recovery on 4 and Smartmi remains unverified on hardware.
Elite lacks this path and can require a debug probe.

## Make a release

A release carries only files that ran on a real unit of their model.

1. Build the file from a commit on `main`, without local changes. The program then names
   its commit in [`91:5`](MIIO_EXTENSIONS.md#faults-and-identity).
2. Sign it with the key of the releases. The version is the one in
   [Cargo.toml](../mcu/Cargo.toml), the build is that of the commit.
3. Install it on a unit and look at it running.
4. Add the file to the [table of unit runs](UNITS.md#add-a-run), in a pull request of its own.
5. Collect the release:

   ```sh
   cargo xtask release --public-key mcu-signing-key.pub.pem mb3.signed.bin vb4.signed.bin --out DIR
   ```

   It checks signature, header, version, commit and the table, and refuses a file with a source path
   of the build machine. `DIR` then holds `<board>.signed.bin`, the public key and `SHA256SUMS`.
   It takes files of the 3H and the 4 Pro. For another model the
   [tool](../mcu/xtask/src/release.rs) has to learn its kind first.
6. Publish exactly these files under the tag `v<version>`. The companion looks for
   `<board>.signed.bin` of the version it belongs with.

Publish the exact file that ran. A new build of the same commit on a
different machine or in another directory can produce different bytes.
