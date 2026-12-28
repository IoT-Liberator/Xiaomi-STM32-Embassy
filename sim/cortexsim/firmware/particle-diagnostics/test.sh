#!/usr/bin/env bash
# Use the project toolchain outside mcu/.cargo, whose linker builds installable images.
set -eu
cd "$(dirname "$0")"
toolchain=$(cd ../../../../mcu && rustup show active-toolchain)
export RUSTUP_TOOLCHAIN="${toolchain%% *}"
target=thumbv7em-none-eabihf
cargo fmt --check
cargo clippy --locked --release --target "$target" -- -D warnings
cargo build --locked --release --target "$target"
out=$(cd "${CARGO_TARGET_DIR:-target}/$target/release" && pwd)
export PARTICLE_PROBE_ELF="$out/particle-diagnostics-sim"
rustfmt --edition 2021 --check ../../tests/particle_diagnostics.rs
cargo clippy --locked --release --manifest-path ../../Cargo.toml --test particle_diagnostics -- -D warnings
cargo test --locked --release --manifest-path ../../Cargo.toml --test particle_diagnostics
