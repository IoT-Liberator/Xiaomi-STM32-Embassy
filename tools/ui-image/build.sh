#!/bin/sh
# One program for the boards with an OLED, 3H, Elite, 4, 4 Pro, Smartmi: GD32F303 and STM32F412.
# Leaves the six files in mcu/target/pack. An experiment, no release is made from it.
#
# The two compiler options are not offered by a stable compiler, hence RUSTC_BOOTSTRAP. Without
# them equal functions of the two families become one, which only one family's files contain.
set -eu
cd "$(dirname "$0")/../../mcu"
[ -d ../vendor/es-f1 ] || python3 ../tools/ui-image/two-hals.py
RUSTC_BOOTSTRAP=1 cargo build --release -p app-purifier --no-default-features --features uni \
    --target thumbv7em-none-eabihf --target-dir target/uni \
    --config 'profile.release.opt-level="z"' \
    --config 'target.thumbv7em-none-eabihf.rustflags=["-Zmerge-functions=disabled","-Zshare-generics=no"]'
elf=target/uni/thumbv7em-none-eabihf/release/app-purifier
python3 ../tools/ui-image/families.py "$elf"
python3 ../tools/ui-image/pack.py "$elf" target/pack
