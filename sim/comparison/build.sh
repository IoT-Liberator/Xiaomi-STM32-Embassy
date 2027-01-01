#!/usr/bin/env bash
# Sourced by both comparison entry points, with mcu as the working directory.
build_candidate() {
  local profile=$1 prefix
  cargo xtask pack --board "$profile"
  prefix="PEMU_$(printf %s "$profile" | tr '[:lower:]' '[:upper:]')"
  export "${prefix}_PACK=$PWD/target/pack/$profile.bin"
}
