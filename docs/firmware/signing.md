# Signing and verifying an MCU package

[Native image layout](image-formats.md) · [Installation](installation.md) · [Recovery](recovery.md)

A signature binds the product, version, build and content digest to a
trusted signer. The ESP32 verifies it before transfer. The controller's
original loader understands its native image format. It needs no project
signing code or key.

## Verify an existing package offline

Run the following commands from `mcu/` with the signed file and a trusted
MCU public key in PEM format. Choose a new output file. The
[extractor](../../mcu/xtask/src/package.rs) refuses to overwrite a file.

```sh
cargo xtask extract --product mb3 mb3.signed.bin \
  --public-key mcu-signing-key.pub.pem --out mb3.native.bin
cargo xtask verify --product mb3 mb3.native.bin
```

`extract` authenticates the package, checks the selected product and
validates the native file. It prints the format, native byte count and
SHA-256. `verify` checks the native format alone. It cannot authenticate
a file or distinguish two products that use the same envelope.
For MSIG v2, compare the extraction with the exact native file supplied
to the signer and simulator.

```sh
cmp target/pack/mb3.bin mb3.native.bin
```

The same comparison works for 4 Pro with `vb4` paths. See
[the sender contract](image-formats.md#signed-files) for how that file
maps to the bytes sent over UART. Offline verification with a test key
does not qualify an image for distribution.

## Build and sign a candidate

From `mcu/`, build one product and keep the printed native SHA-256.

```sh
cargo xtask pack --product mb3 --locked
cargo xtask verify --product mb3 target/pack/mb3.bin
```

Use the [companion repository](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
with the **0.9.5 MSIG v2 signer**. The private key stays outside all
repositories and logs. The ESP32 must trust the matching MCU public key.
ESP32 OTA has a separate signing key. A development key works only with
a companion built to trust it.

The MCU reports the version in [Cargo.toml](../../mcu/Cargo.toml) and the
[build identifier](../../mcu/xtask/src/cargo.rs) compiled into the image.
For a clean tracked tree this is the first eight hexadecimal digits of
the commit. Tracked changes or unavailable Git metadata give a development
build of zero. The signing tool expects a **decimal** build. Supply the
same value, including zero. Signing cannot change the compiled identity.

The example uses a local development build of 0.9.5 with build zero.
`ESP32_DIR` names the companion checkout and `MCU_KEY_PATH` the path to
the development signing key. The public file must be its trusted counterpart.

```sh
compiled_build=00000000
python3 -B "$ESP32_DIR/tools/sign-mcu-image.py" sign --product mb3 \
  --key "$MCU_KEY_PATH" --version "0.9.5+$((0x${compiled_build}))" \
  target/pack/mb3.bin mb3.signed.bin
python3 -B "$ESP32_DIR/tools/sign-mcu-image.py" verify \
  --public-key mcu-signing-key.pub.pem mb3.signed.bin
```

For a clean build set `compiled_build` to the actual eight digits recorded
at build time. Use `--product vb4` and the matching file names for 4 Pro.
Verify the version and product, then run the offline extraction above.
The digest for a LAN download covers the **entire signed package**.
The digest for a unit record covers the **native packer output**.

## MSIG header

All offsets below start at package byte zero. Integers are little-endian
except the two signature components. CRC-32 uses reflected polynomial
`0xEDB88320`, initial value zero and no final XOR.

| Offset | Bytes | Field |
| --- | ---: | --- |
| `0x00` | 4 | Nonzero CRC-32 over bytes from offset 8 through the end |
| `0x04` | 4 | Complete package length |
| `0x08` | 4 | ASCII `MSIG` |
| `0x0C` | 2 | Format 2 for new packages, 1 for earlier packages |
| `0x0E` | 1 | Kind 1 for mb3, 2 for meb1, 3 for mb5, 4 for vb4, 5 for za1 |
| `0x0F` | 1 | Algorithm 1, ECDSA P-256 with SHA-256 |
| `0x10` | 6 | Major, minor and patch, two bytes each |
| `0x16` | 2 | Zero |
| `0x18` | 4 | Build number |
| `0x1C` | 4 | Complete package length repeated in the signed fields |
| `0x20` | 8 | First eight bytes of SHA-256 of the uncompressed 65-byte public point |
| `0x28` | 32 | SHA-256 of all bytes starting at `0x200` |
| `0x48` | 64 | Signature over the 64 bytes at `0x08–0x47`, big-endian `r` then `s`, 32 bytes each |
| `0x88` | 376 | All `ff` |
| `0x200` | Variable | Entire native file for v2 |

The v2 verifier checks the 504 reserved bytes in the [native 3H header](image-formats.md#3h-primary-slot).
For the other four OLED products it checks the matching
`<selector> stock-loader` marker and rejects conflicting product markers.
A shared transfer layout alone cannot distinguish 4 from 4 Pro.

### Compatibility with 0.9.4

For **3H v1** the signing fields occupy part of the native header.
The digest at `0x28` covers the program after that header. The authenticated
file itself is the native image and must remain intact, including its CRC.
The release tool can reconstruct the unsigned packer fingerprint on a
private copy for comparison with the historical unit record. That copy
is never sent. For the other OLED products both formats put the complete
native file after the first 512 bytes.

## Release eligibility

Only Mi Air Purifier 3H (`mb3`) and Xiaomi Smart Air Purifier 4 Pro
(`vb4`) can enter a release. Each file needs a matching
[unit record](../validation/units.md#add-a-run) from a clean commit on
`main`. Qualification applies to the exact bytes tested. A rebuild may
differ even at the same commit.

After separate approval for hardware validation, record the run in its
own pull request. The [release collector](../../mcu/xtask/src/release.rs)
checks the pinned public key, signature, product, format, version, build,
native fingerprint and embedded source paths. It accepts v2 for 0.9.5
and later and v1 for earlier releases. Use an empty output directory.

```sh
cargo xtask release --public-key mcu-signing-key.pub.pem \
  mb3.signed.bin vb4.signed.bin --out release-files
```

The result contains the accepted signed files, public key and
`SHA256SUMS`. The command does not create a tag or upload anything.
A separately approved release uses tag `v<version>` and the
[matching format channel](installation.md#radio-migration).
