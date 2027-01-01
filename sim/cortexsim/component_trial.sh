#!/bin/sh
# Assemble a new product using each existing component set. Only the new
# declaration and a registry row may change. The original product must stay
# out of the selected ARM module tree even though its parts remain reusable.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(cd "${1:?provide an existing scratch directory}" && pwd)
trial=$(mktemp -d "$scratch/components.XXXXXX")
printf 'Component build in %s\n' "$trial"
export TMPDIR="$trial" CARGO_NET_OFFLINE=true XTASK_LOCKED=1
unset CARGO_TARGET_DIR
rsync -a --exclude=target --exclude='.evidence*' --exclude='*.pem' "$root/mcu" "$trial/"
cd "$trial/mcu"
# Enumerate the unmodified registry before adding the trial selector.
selectors=$(cargo --locked --offline xtask catalogue --selectors)
registry=products/purifier/registry.rs
product=products/purifier/synth/mod.rs
mkdir "$(dirname "$product")"
awk '{ print } /\$consumer![[:space:]]*\{/ { print "            Synth => synth," }' "$registry" > "$trial/registry.rs"
cp "$trial/registry.rs" "$registry"
failed=0
for id in $selectors; do
    # Keep the SKU's protocol intact. Its identity on the wire is independent
    # of the build selector under test. Reference the actual component files.
    awk -v id="$id" '
        /^pub(\(crate\))? mod [a-z]+;$/ {
            module = $NF
            sub(/;$/, "", module)
            print "#[path = \"../" id "/" module ".rs\"]"
        }
        { sub("id: \"" id "\",", "id: \"synth\","); print }
    ' "products/purifier/$id/mod.rs" > "$product"
    if ! cargo xtask --offline --locked --product synth build > "$trial/$id.log" 2>&1; then
        printf 'FAIL %s\n' "$id"
        grep -E '^error|^warning' "$trial/$id.log" | head -8
        failed=1
        continue
    fi
    # The extra row must enter the CI inventory without displacing its donor.
    registered=$(cargo --locked --offline xtask catalogue --selectors)
    if [ "$registered" != "$(printf 'synth\n%s' "$selectors")" ]; then
        echo "Unexpected catalogue after reusing $id components: $registered" >&2
        exit 1
    fi
    # The final binary also depends on the host's catalogue via build.rs.
    # Inspect the target crate's own rustc depfile to exclude host inputs.
    grep -Fl "products/purifier/synth/../$id/protocol.rs" \
        target/synth/*/release/deps/purifier_profiles-*.d > "$trial/$id.deps"
    while IFS= read -r dep; do
        grep -Fq 'products/purifier/synth/mod.rs' "$dep"
        if grep -Eo 'products/purifier/[^/ ]+/mod.rs' "$dep" | grep -Fvq 'products/purifier/synth/mod.rs'; then
            echo "Reused an entire product instead of its components: $id" >&2
            exit 1
        fi
    done < "$trial/$id.deps"
    printf 'PASS %s\n' "$id"
done

[ "$failed" -eq 0 ] || exit "$failed"

# Now keep each product and move only its controls to a new PCB. These
# assemblies must compile without editing selectors, drivers or the HAL.
boards=boards/purifier
sed -e 's/AC_M6_B01/TRIAL_HAL/g' \
    -e 's/key: "ac-m6-b01".*/key: "trial-hal", id: "trial-hal", revision: Unknown,/' \
    -e 's/rear: PC12/rear: PC11/' "$boards/ac_m6_b01.rs" > "$boards/trial_hal.rs"
sed -e 's/RMB1_BOARD/TRIAL_REG/g' \
    -e 's/key: "rmb1".*/key: "trial-reg", id: "trial-reg", revision: Unknown,/' \
    -e 's/primary: PB14/primary: PB15/' \
    -e 's/secondary: PB15/secondary: PB14/' "$boards/rmb1_board.rs" > "$boards/trial_reg.rs"

awk '
    { print }
    /^    hal \{$/ { print "        trial_hal: TRIAL_HAL => TrialHal \"wiring-trial-hal\"," }
    /^    registers \{$/ { print "        trial_reg: { TRIAL_REG \"wiring-trial-reg\" }," }
' "$boards/mod.rs" > "$trial/boards.rs"
cp "$trial/boards.rs" "$boards/mod.rs"
awk '
    { print }
    /^\[features\]$/ { print "wiring-trial-hal = []\nwiring-trial-reg = []" }
' products/purifier/Cargo.toml > "$trial/features.toml"
cp "$trial/features.toml" products/purifier/Cargo.toml

check_wiring() {
    spec=products/purifier/$1/mod.rs
    sed "s/$2/$3/g" "$spec" > "$trial/variant.rs"
    cp "$trial/variant.rs" "$spec"
    cargo xtask --offline --locked inspect --product "$1" --explain > "$trial/$3.inspect"
    grep -Fq "$4" "$trial/$3.inspect"
    cargo xtask --offline --locked --product "$1" build > "$trial/$3.log" 2>&1 || {
        tail -20 "$trial/$3.log" >&2
        exit 1
    }
    printf 'PASS %s wiring for %s\n' "$3" "$1"
}

check_wiring mb3 AC_M6_B01 TRIAL_HAL 'PC11 rear_button'
check_wiring rmb1 RMB1_BOARD TRIAL_REG 'keys PB15 / PB14 active low'
