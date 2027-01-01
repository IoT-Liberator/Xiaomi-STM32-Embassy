#!/bin/sh
# Exercise independent changes to the control schedule and CPU clock.
# Usage: sim/cortexsim/configuration_trial.sh EXISTING_SCRATCH_DIRECTORY
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(cd "${1:?provide an existing scratch directory}" && pwd)
trial=$(mktemp -d "$scratch/configuration-trial.XXXXXX")
printf 'Synthetic builds in %s\n' "$trial"
export TMPDIR="$trial"
unset CARGO_TARGET_DIR
export XTASK_LOCKED=1
cd "$root"
mkdir -p "$trial/sim"
rsync -a --exclude=target --exclude='.evidence*' --exclude='*.pem' mcu "$trial/"
rsync -a --exclude=target --exclude='.evidence*' --exclude='*.pem' sim/cortexsim "$trial/sim/"
cd "$trial/mcu"
board=boards/purifier/ac_m6_b01.rs
product=products/purifier/mb3/mod.rs
cp "$board" "$trial/assembly.rs"
cp "$product" "$trial/product.rs"
for mhz in 56 48 96; do
    if [ "$mhz" = 56 ]; then
        sed 's/Execution::AsyncTasks/Execution::Cooperative/' "$trial/product.rs" > "$product"
        schedule=Cooperative
    else
        cp "$trial/product.rs" "$product"
        sed "s/frequency: 56 MHz/frequency: ${mhz} MHz/" "$trial/assembly.rs" > "$board"
        schedule=AsyncTasks
    fi
    printf '\nAC-M6-B01 at %s MHz, %s\n' "$mhz" "$schedule"
    cargo xtask inspect --product mb3 > "$trial/$mhz.txt"
    grep -E "Execution +$schedule$" "$trial/$mhz.txt"
    # This variable selects an independent test fixture. It never sets RCC.
    export SIM_MB3_CLOCK_MHZ="$mhz"
    cargo xtask pack --board mb3
    cargo xtask verify --board mb3 target/pack/mb3.bin
    (cd ../sim/cortexsim && cargo run --locked --release --example check_elf -- mb3)
    for suite in smoke buzzer climate control_timing link safety sensor_bus supervisor_deadline; do
        cargo xtask sim --board mb3 --suite "$suite" -- --nocapture
    done
    cargo xtask sim --board mb3 --suite startup the_first_motor_pulse_uses_the_requested_divider -- --nocapture
done
