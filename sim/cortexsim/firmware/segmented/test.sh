#!/usr/bin/env bash
# ../../tests/segmented.rs starts each ELF at src/main.rs::reset and tests the UART, including
# rejected update requests. Cargo discovers this test under tests/.
set -eu
cd "$(dirname "$0")/../../../../mcu"
# The defect runner supplies an isolated source tree. The test binary
# always comes from the original checkout, independent of the mutation.
sources=${1:-"$PWD/.."}
for board in mb4 mb4a rmb1; do
  bash "$sources/sim/cortexsim/firmware/segmented/build.sh" "$board"
  name=$(printf %s "$board" | tr '[:lower:]' '[:upper:]')
  export "PEMU_${name}_ELF=$sources/mcu/target/$board/thumbv6m-none-eabi/release/segmented-sim"
done
cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml --test segmented
