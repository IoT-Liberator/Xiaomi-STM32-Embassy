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
exit "$failed"
