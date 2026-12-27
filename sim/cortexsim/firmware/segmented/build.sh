#!/usr/bin/env bash
# Build the selected controller into a per-profile target directory.
set -eu
cd "$(dirname "$0")/../../../../mcu"
case "$1" in mb4|mb4a|rmb1) ;; *) echo "Unknown segment panel" >&2; exit 1 ;; esac
cargo build --manifest-path ../sim/cortexsim/firmware/segmented/Cargo.toml --release --locked \
  --features "$1" --target thumbv6m-none-eabi --target-dir "target/$1"
