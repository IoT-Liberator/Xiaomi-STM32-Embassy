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

# A change of SCL to another legal pad must preserve every other setting.
lite=boards/purifier/rmb1_board.rs
cp "$lite" "$trial/lite.rs"
cargo xtask --offline --locked --product rmb1 inspect --explain > "$trial/lite.txt"
sed 's/scl: PB8, sda: PB9/scl: PB6, sda: PB9/' "$trial/lite.rs" > "$lite"
cargo xtask --offline --locked --product rmb1 inspect --explain > "$trial/alternate-pad.txt"
grep -Fq 'SCL PB6 SDA PB9' "$trial/alternate-pad.txt"
sed 's/SCL PB6 SDA PB9/SCL PB8 SDA PB9/' "$trial/alternate-pad.txt" | cmp "$trial/lite.txt" -

# The same instance number on a different peripheral cannot drive a UART.
sed 's/USART2 (/TIM2 (/' "$trial/lite.rs" > "$lite"
if cargo xtask --offline --locked --product rmb1 inspect > "$trial/wrong-controller.log" 2>&1; then
    echo 'TIM2 was accepted in place of USART2' >&2
    exit 1
fi
grep -Fm1 'expected a UART or USART controller' "$trial/wrong-controller.log"
cp "$trial/lite.rs" "$lite"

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
board=boards/purifier/ac_m6_b01.rs
cp "$board" "$trial/equipped.rs"
for variant in oled headless factory-direct factory-indexed sparse-crc sparse-bytes without-panel-and-reader; do
    cp "$trial/equipped.rs" "$board"
    case "$variant" in
        headless|without-panel-and-reader)
            sed 's/Ui::Oled(Artwork::ThreeH)/Ui::None/' "$fixtures/product.rs" > "$product"
            ;;

        sparse-*)
            # Keep the display, change only storage and remove the reader.
            # The wear record belongs to the unit and has no tag identity.
            sed '/^            RFID at /d' "$trial/equipped.rs" > "$board"
            case "$variant" in
                sparse-crc) prefs=CrcRecords; counter=MinutesWithCrc ;;
                sparse-bytes) prefs=ByteCells; counter=Seconds ;;
            esac
            codec="crate::storage::SparseLayout {preferences: crate::storage::PreferenceMap::$prefs, filter: crate::storage::FilterRecord::$counter}"
            sed "s/Storage::Records(SettingsMap::FullRecords)/Storage::Sparse($codec)/" "$fixtures/product.rs" > "$product"
            ;;
        *) cp "$fixtures/product.rs" "$product" ;;
    esac
    case "$variant" in
        oled|headless|without-panel-and-reader) cp "$fixtures/radio_buffered.rs" "$radio" ;;
        factory-direct|sparse-crc) cp "$fixtures/radio_factory.rs" "$radio" ;;
        factory-indexed|sparse-bytes)
            sed -e 's/::mb4::/::rmb1::/' -e 's@../mb4/protocol.rs@../rmb1/protocol.rs@' \
                "$fixtures/radio_factory.rs" > "$radio"
            ;;
    esac

    if [ "$variant" = without-panel-and-reader ]; then
        # The last trial changes the physical declaration itself. Neither
        # the HAL nor CortexSim may claim pads for these absent components.
        sed -e '/^    spi {/,/^    }/d' -e '/^            RFID at /d' "$board" > "$trial/board.rs"
        cp "$trial/board.rs" "$board"
        # The built-in variant shares the same PCB and participates in the
        # catalogue's const checks even while the trial selector is active.
        mb3=products/purifier/mb3/mod.rs
        sed 's/Ui::Oled(Artwork::ThreeH)/Ui::None/' "$mb3" > "$trial/mb3.rs"
        cp "$trial/mb3.rs" "$mb3"
    fi

    image="$trial/$variant.bin"
    elf="$trial/$variant.elf"
    cargo xtask --offline --locked --product synth pack --out "$image"
    cp target/synth/thumbv7em-none-eabihf/release/purifier "$elf"
    cargo xtask --offline --locked --product synth inspect --elf "$elf"
    cargo xtask --offline --locked --product synth verify "$image"
    (cd ../sim/cortexsim && cargo run --locked --release --example composition -- "$variant" "$image" "$elf")
done
