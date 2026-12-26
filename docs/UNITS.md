# Runs on real units

| Model | On a real unit | In the simulator |
|---|---|---|
| 3H | 0.9.4, on two units, installed by the original loader | [Packed application scenarios](../sim/cortexsim/README.md) for `mb3` |
| 4 Pro | 0.9.3 and 0.9.4, installed by the original loader | Packed application scenarios for `vb4` |
| Elite, 4, Smartmi | Nothing | Packed application scenarios for `meb1`, `mb5` and `za1` |

The simulator column describes the [CI jobs](CI.md) for a revision.
It does not record their results or a run of a private firmware image.

Updates: a 3H and a 4 Pro were taken back to their original firmware through the
original loader. How the loaders of [Elite, 4 and Smartmi](UPDATE_ENTRY.md#the-file-for-each-model)
take a file has not been seen.

## Files for a release

A release carries a file only if that very file ran on a real unit of its model.
The table lists the files as the packer writes them. An updater takes only their signed
copies, so `cargo xtask release` takes those. It checks the signature with the public key
of the releases, looks the content up in this table, and compares version and commit. It
refuses every other file. All models are built and simulated in [CI](CI.md) all the same.

| Model | Selector | Version | Commit | Bytes | SHA-256 |
|---|---|---|---|---:|---|
| 3H | `mb3` | 0.9.4 | `d4c6150b4d4d362eb12e030e5eea318ac4d90fa5` | 202776 | `9214b4f354cc4a3c1b15117d3d492ee0b68bed3717159d4232e2ad394856df68` |
| Elite | `meb1` | — | — | — | — |
| 4 | `mb5` | — | — | — | — |
| 4 Pro | `vb4` | 0.9.3 | `6a6e8e9ee68297a29b27f7f621ae667bb3b901d0` | 227330 | `323143155f4d4407b4bde273599b84b6914b66135367bdbde1a0702d27e31d1e` |
| 4 Pro | `vb4` | 0.9.4 | `d4c6150b4d4d362eb12e030e5eea318ac4d90fa5` | 227330 | `d2514ff1e568a6d72bbdb317dc813a4683d6c3caa6609725413a99020ac7ea33` |
| Smartmi | `za1` | — | — | — | — |

- **3H, 0.9.4**: sent over the local network by the companion to two units with an earlier
  Rust firmware. The original loader took it at the first attempt, in 47 s on each. On both
  since 25 December 2026. `91:5` names this file, and `91:4` the length and CRC of its signed
  copy, which differs in the first 136 bytes: CRC and signature. Fan at its target speed,
  particle sensor, temperature and humidity answer without a fault, and the stored settings
  and the filter's life are kept. The manual level starts at 1 again, as on the original in
  the simulator. One of the two was read every ten minutes for an hour, without a fault or
  a restart. **`cargo xtask release` refuses this file**: it holds paths of the machine that
  built it.
- **4 Pro, 0.9.3**: taken by the original loader over `miIO.ota`. It ran with the original
  ESP32 firmware and with the companion's 0.9.3. This file was built from the
  sources of the commit before it was made, so its `91:5` names no commit.
- **4 Pro, 0.9.4**: sent over the local network by the companion, which has it signed, and
  taken by the original loader at the first attempt in 74 s. On the unit since 25 December
  2026. `91:4` and `91:5` name this file. Fan at its target speed, particle sensor, temperature
  and humidity answer without a fault, and the stored settings and the filter's life are kept.

## Add a run

Build the file from a commit on `main` without local changes. `91:5` on the unit
then names that commit. [Property `91:4`](MIIO_EXTENSIONS.md#faults-and-identity)
reports the running slot on 3H and the program region on the other boards. Add the
row in a pull request of its own. No serial numbers, tokens, tag numbers or names
of units.
