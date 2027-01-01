#!/bin/sh
# Usage: sim/cortexsim/composition_trial.sh EXISTING_SCRATCH_DIRECTORY
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(cd "${1:?provide an existing scratch directory}" && pwd)
trial=$(mktemp -d "$scratch/composition-trial.XXXXXX")
printf 'Synthetic composition in %s\n' "$trial"
export TMPDIR="$trial"
unset CARGO_TARGET_DIR
export CARGO_NET_OFFLINE=true XTASK_LOCKED=1

mkdir -p "$trial/sim"
rsync -a --exclude=target --exclude='.evidence*' --exclude='*.pem' "$root/mcu" "$trial/"
rsync -a --exclude=target --exclude='.evidence*' --exclude='*.pem' "$root/sim/cortexsim" "$trial/sim/"
cd "$trial/mcu"
registry=products/purifier/registry.rs
product=products/purifier/synth/mod.rs
if grep -q 'Synth => synth,' "$registry"; then
    printf '%s\n' "Synthetic selector already registered" >&2
    exit 1
fi
mkdir "$(dirname "$product")"
awk '{ print } /^[[:space:]]+Mb3 => mb3,$/ { print "                Synth => synth," }' "$registry" > "$trial/registry.rs"
cp "$trial/registry.rs" "$registry"

for display in oled headless; do
    fixture=../sim/cortexsim/fixtures/composition/product.rs
    case "$display" in
        oled) cp "$fixture" "$product" ;;
        headless) sed 's/Ui::Oled(Artwork::ThreeH)/Ui::None/' "$fixture" > "$product" ;;
    esac
    image="$trial/$display.bin"
    elf="$trial/$display.elf"
    cargo xtask pack --product synth --out "$image"
    cargo xtask verify --product synth "$image"
    cp target/synth/thumbv7em-none-eabihf/release/purifier "$elf"
    (cd ../sim/cortexsim && cargo run --locked --release --example composition -- "$display" "$image" "$elf")
done
