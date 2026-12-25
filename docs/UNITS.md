# Runs on real units

| Model | On a real unit | In the simulator |
|---|---|---|
| 3H | Earlier firmware, installed by the original loader | The present file, every scenario |
| 4 Pro | 0.9.3, installed by the original loader | The present file, every scenario |
| Elite, 4, Smartmi | Nothing | The present file, every scenario |

Updates: a 3H and a 4 Pro were taken back to their original firmware through the
original loader. How the loaders of [Elite, 4 and Smartmi](UPDATE_ENTRY.md#the-file-for-each-model)
take a file has not been seen.

## Files for a release

A release carries a file only if that very file ran on a real unit of its model.
`cargo xtask release` reads this table and refuses every other file. All models
are built and simulated in [CI](CI.md) all the same.

| Model | Selector | Version | Commit | Bytes | SHA-256 |
|---|---|---|---|---:|---|
| 3H | `mb3` | — | — | — | — |
| Elite | `meb1` | — | — | — | — |
| 4 | `mb5` | — | — | — | — |
| 4 Pro | `vb4` | 0.9.3 | `6a6e8e9ee68297a29b27f7f621ae667bb3b901d0` | 227330 | `323143155f4d4407b4bde273599b84b6914b66135367bdbde1a0702d27e31d1e` |
| Smartmi | `za1` | — | — | — | — |

- **3H**: earlier firmware ran on a real unit, with the original ESP32 and with the
  companion. No file built from this repository has been recorded on one, so none
  can be released yet.
- **4 Pro**: taken by the original loader over `miIO.ota`. It ran with the original
  ESP32 firmware and with the companion's 0.9.3. This file was built from the
  sources of the commit before it was made, so its `91:5` names no commit.

## Add a run

Build the file from a commit on `main` without local changes. `91:5` on the unit
then names that commit, and `91:4` the length and CRC-32 of the program. Add the
row in a pull request of its own. No serial numbers, tokens, tag numbers or names
of units.
