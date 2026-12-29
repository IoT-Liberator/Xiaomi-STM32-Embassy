#!/usr/bin/env bash
# The fault runner supplies a disposable source tree. Refuse to pack it.
set -eu
cd "$(dirname "$0")/../../../../mcu"
for board in mb4 mb4a rmb1; do
  name=$(printf %s "$board" | tr '[:lower:]' '[:upper:]')
  if [[ $# == 0 ]]; then
    cargo xtask pack --board "$board"
    export "PEMU_${name}_PACK=$PWD/target/pack/$board.bin"
  else
    test -f "$1/mcu/DEFECT"
    (cd "$1/mcu" && cargo xtask build --board "$board")
    export PEMU_DEFECT_TREE=1
    export "PEMU_${name}_ELF=$1/mcu/target/$board/thumbv6m-none-eabi/release/purifier"
  fi
done
# Exercise the full baseline and then only the judges for the injected fault.
if [[ ${2-baseline} != baseline ]]; then
  set -- --exact "${2}mb4" "${2}mb4a" "${2}rmb1"
else
  set --
fi
cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml --test segmented -- "$@"
