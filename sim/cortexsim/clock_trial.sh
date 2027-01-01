#!/bin/sh
# Exercise alternative AC-M6-B01 declarations without editing the checkout.
# Usage: sim/cortexsim/clock_trial.sh EXISTING_SCRATCH_DIRECTORY
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(cd "${1:?provide an existing scratch directory}" && pwd)
trial=$(mktemp -d "$scratch/clock-trial.XXXXXX")
printf 'Synthetic clock builds in %s\n' "$trial"
export TMPDIR="$trial"
unset CARGO_TARGET_DIR
export XTASK_LOCKED=1
cd "$root"
mkdir -p "$trial/sim"
rsync -a --exclude=target --exclude='.evidence*' --exclude='*.pem' mcu "$trial/"
rsync -a --exclude=target --exclude='.evidence*' --exclude='*.pem' sim/cortexsim "$trial/sim/"
cd "$trial/mcu"
board=boards/purifier/ac_m6_b01.rs
cp "$board" "$trial/production.rs"
for mhz in 48 96; do
    printf '\nAC-M6-B01 at %s MHz\n' "$mhz"
    sed "s/56_000_000/${mhz}_000_000/" "$trial/production.rs" > "$board"
    # This variable selects an independent test fixture. It never sets RCC.
    export SIM_MB3_CLOCK_MHZ="$mhz"
    cargo xtask pack --board mb3
    cargo xtask verify --board mb3 target/pack/mb3.bin
    (cd ../sim/cortexsim && cargo run --locked --release --example check_elf -- mb3)
    for suite in smoke buzzer climate control_timing link safety sensor_bus supervisor_deadline; do
        cargo xtask sim --board mb3 --suite "$suite" -- --nocapture
    done
done
