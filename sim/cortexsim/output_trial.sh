#!/bin/sh
# Compile real target HAL paths with one output circuit substituted at a time.
# No image from this experiment is eligible for installation.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(cd "${1:?provide an existing scratch directory}" && pwd)
trial=$(mktemp -d "$scratch/output-trial.XXXXXX")
printf 'Output substitutions in %s\n' "$trial"
export TMPDIR="$trial" CARGO_NET_OFFLINE=true XTASK_LOCKED=1
unset CARGO_TARGET_DIR
rsync -a --exclude=target --exclude='.evidence*' --exclude='*.pem' "$root/mcu" "$trial/"
cd "$trial/mcu"
boards=boards/purifier
mkdir "$trial/original"
cp "$boards/meb1_board.rs" "$trial/original/"
failures=0

build() {
    id=$1
    test_case=$2
    log=$trial/$test_case.log
    if cargo xtask --offline --locked --product "$id" build > "$log" 2>&1; then
        printf 'PASS %s\n' "$test_case"
    else
        printf 'FAIL %s\n' "$test_case"
        grep -E '^error|^warning' "$log" | head -8
        failures=1
    fi
}

# A spare output on the same board must not require a different buzzer.
sed '/hold_high_after_inputs: PB9/i\
        hold_high: [PC13],
' "$boards/ac_m6_b01.rs" > "$trial/with-pad.rs"
cp "$trial/with-pad.rs" "$boards/ac_m6_b01.rs"
grep -Fq 'hold_high: [PC13]' "$boards/ac_m6_b01.rs"
build mb3 fixed_gate_with_held_pad

# The application receiver must also work on a drive without a switched rail.
sed -e '/rail: PD2 initial Low/d' -e '/release: PC0 initial High/d' \
    "$trial/original/meb1_board.rs" > "$boards/meb1_board.rs"
if grep -Eq 'rail:|release:' "$boards/meb1_board.rs"; then exit 1; fi
build meb1 update_without_supply_pads

# Keep the timer and pad routing unchanged when fitting a fixed-pitch circuit.
cp "$trial/original/meb1_board.rs" "$boards/"
for pairing in 'meb1 meb1_board' 'mb5 mb5_board'; do
    id=${pairing% *}
    board=$boards/${pairing#* }.rs
    sed -E -e 's/(Chime|Sequenced) ActiveHigh idle Low initial Silent/Gate ActiveHigh idle Low initial Silent/' \
        -e '/strike: PA1 active_high/d' "$board" > "$trial/gate.rs"
    cp "$trial/gate.rs" "$board"
    grep -Fq 'Gate ActiveHigh idle Low initial Silent' "$board"
    outputs=products/purifier/$id/outputs.rs
    sed -E 's/sounds: SoundSet::[A-Za-z]+/sounds: SoundSet::Chirp/' \
        "$outputs" > "$trial/chirp.rs"
    cp "$trial/chirp.rs" "$outputs"
    build "$id" "$id-fixed-pitch"
done
exit "$failures"
