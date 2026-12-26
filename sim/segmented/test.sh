#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/../../mcu"
for board in mb4 mb4a rmb1; do
  ../sim/segmented/build.sh "$board"
  name=$(printf %s "$board" | tr '[:lower:]' '[:upper:]')
  export "PEMU_${name}_ELF=$PWD/target/$board/thumbv6m-none-eabi/release/segmented-sim"
done
cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml --test segmented
