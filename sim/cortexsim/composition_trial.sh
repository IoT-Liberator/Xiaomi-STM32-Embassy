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
awk '{ print } /\$consumer![[:space:]]*\{/ { print "            Synth => synth," }' "$registry" > "$trial/registry.rs"
cp "$trial/registry.rs" "$registry"

fixtures=../sim/cortexsim/fixtures/composition
radio=products/purifier/synth/radio.rs
for variant in oled headless factory-direct factory-indexed; do
    case "$variant" in
        headless) sed 's/Ui::Oled(Artwork::ThreeH)/Ui::None/' "$fixtures/product.rs" > "$product" ;;
        *) cp "$fixtures/product.rs" "$product" ;;
    esac
    case "$variant" in
        oled|headless) cp "$fixtures/radio_buffered.rs" "$radio" ;;
        factory-direct) cp "$fixtures/radio_factory.rs" "$radio" ;;
        factory-indexed) sed 's@../mb4/protocol.rs@../rmb1/protocol.rs@' "$fixtures/radio_factory.rs" > "$radio" ;;
    esac

    image="$trial/$variant.bin"
    elf="$trial/$variant.elf"
    cargo xtask --offline --locked --product synth pack --out "$image"
    cp target/synth/thumbv7em-none-eabihf/release/purifier "$elf"
    cargo xtask --offline --locked --product synth inspect --elf "$elf"
    cargo xtask --offline --locked --product synth verify "$image"
    (cd ../sim/cortexsim && cargo run --locked --release --example composition -- "$variant" "$image" "$elf")
done
