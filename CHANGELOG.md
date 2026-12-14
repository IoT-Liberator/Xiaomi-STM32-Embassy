# Changelog

## 0.9.0

This release covers five air purifier controllers. The [board comparison](docs/PURIFIER_PROFILES.md)
describes the differences in sensor inputs, fan speeds, display and storage.

- **Mi Air Purifier 3H** (`mb3`) retains the original bootloader and its 512-byte
  slot header. Earlier 3H builds have run on a physical AC-M6-B01. The release
  tests use the host toolchain and simulation.
- **Elite** (`meb1`), **4** (`mb5`), **4 Pro** (`vb4`) and **Smartmi** (`za1`)
  are emulator targets only. Each has a separate firmware build and Renode
  platform. The tests boot both the ELF and the payload from a verified
  simulator transfer. Hardware installation is unsupported.
- The [MIIO capability table](docs/MIIO_EXTENSIONS.md#applicability) lists
  availability per board. A companion can query service 91 before enabling
  optional features.
- The Rust workspace uses version `0.9.0`. Builds with the default build number
  report `0.9.0+00000000` through property `91:5` and `0900` through
  `mcu_version`. The latter contains two digits each for minor and patch.
  The wire format and [image layouts](docs/IMAGE_FORMAT.md) are unchanged.

See [local validation](docs/LOCAL_VALIDATION.md) for reproducible checks.
Keep simulator transfers, development ELFs and `boot-3h` off physical devices.
