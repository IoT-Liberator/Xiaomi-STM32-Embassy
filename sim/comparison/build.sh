#!/usr/bin/env bash
# Sourced by both comparison entry points, with mcu as the working directory.
build_candidate() {
  local profile=$1 kind candidate prefix
  case "$profile" in
    mb4|mb4a|rmb1)
      ../sim/cortexsim/firmware/segmented/build.sh "$profile"
      kind=ELF
      candidate="target/$profile/thumbv6m-none-eabi/release/segmented-sim" ;;
    mb3|meb1|mb5|vb4|za1)
      cargo xtask pack --board "$profile"
      kind=PACK
      candidate="target/pack/$profile.bin" ;;
    *) exit 1 ;;
  esac
  prefix="PEMU_$(printf %s "$profile" | tr '[:lower:]' '[:upper:]')"
  export "${prefix}_$kind=$PWD/$candidate"
}
