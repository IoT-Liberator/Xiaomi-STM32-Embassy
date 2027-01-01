#!/usr/bin/env bash
# Build the protocol-1 stdio server and its machine-readable board list.
set -euo pipefail

if [[ $# != 1 || -z $1 ]]; then
    echo "Usage: $0 OUTPUT_DIRECTORY" >&2
    exit 2
fi
mkdir -p "$1"
out=$(cd "$1" && pwd -P)
sim=$(cd "$(dirname "$0")" && pwd -P)

# During a coordinated local trial, fetch the exact locked git object
# from the owner's checkout. Keep Cargo.lock and the checkout untouched.
if [[ -n ${CORTEXSIM_ROOT:-} ]]; then
    root=$(git -C "$CORTEXSIM_ROOT" rev-parse --show-toplevel)
    pin=$(sed -n 's/^cortexsim-core = .*rev = "\([0-9a-f]*\)".*/\1/p' "$sim/Cargo.toml")
    if [[ -z $pin || $(git -C "$root" rev-parse HEAD) != "$pin" ]]; then
        echo "CORTEXSIM_ROOT must be at the simulator revision $pin" >&2
        exit 1
    fi
    index=${GIT_CONFIG_COUNT:-0}
    export GIT_CONFIG_COUNT=$((index + 1))
    export "GIT_CONFIG_KEY_$index=url.file://$root.insteadOf"
    export "GIT_CONFIG_VALUE_$index=https://github.com/IoT-Liberator/CortexSim"
    export CARGO_NET_GIT_FETCH_WITH_CLI=true
fi
cd "$sim/../../mcu"   # Use the firmware project's pinned Rust toolchain.
cargo build --manifest-path "$sim/Cargo.toml" --locked --release \
    --target-dir "$out" --bin ambassador-cosim
"$out/release/ambassador-cosim" --boards > "$out/release/boards.json"
