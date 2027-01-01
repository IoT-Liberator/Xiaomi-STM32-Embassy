#!/usr/bin/env bash
# Build the neutral UART probe from the locked core checkout, with its own
# linker flags, and run the protocol checks on the appliance registry.
set -euo pipefail

sim=$(cd "$(dirname "$0")" && pwd -P)
cd "$sim/../../mcu"
RUSTUP_TOOLCHAIN=$(rustup show active-toolchain | cut -d' ' -f1)
export RUSTUP_TOOLCHAIN
manifest="$sim/Cargo.toml"
core=$(cargo metadata --manifest-path "$manifest" --locked --format-version 1 |
    jq -er '.packages[] | select(.name == "cortexsim-core") | .manifest_path')
probe=$(cd "$(dirname "$core")/../../probes/cosim" && pwd -P)
out="$sim/target/cosim-probe"
target=thumbv7em-none-eabihf

(cd "$probe" && cargo build --locked --release --target-dir "$out" --target "$target")
export CORTEXSIM_COSIM_PROBE="$out/$target/release/probe-cosim"
cargo test --manifest-path "$manifest" --locked --release --test cosim_server
