#!/usr/bin/env bash
# Run only from a reviewed checkout on an isolated machine. No artifact uploads.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../../mcu"
: "${OEM_REFERENCE_DIR:?set the private input directory}"
: "${TMPDIR:?use a private temporary volume}"
temp=$(mktemp -d "$TMPDIR/purifier.XXXXXXXX")
trap 'rm -rf -- "$temp"' EXIT
export XTASK_LOCKED=1 CARGO_NET_OFFLINE=true RUST_BACKTRACE=0
# Compile before bringing a reference into the temporary directory.
cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml --test stock
failed=0
while read -r profile revision region version digest extra || [[ -n $profile ]]; do
  [[ -n $profile && $profile != "#" ]] || continue
  [[ $profile =~ ^[a-z0-9]+$ && $digest =~ ^[0-9a-f]{64}$ && -z $extra ]] || exit 1
  case "$profile" in
    mb4|mb4a|rmb1)
      ../sim/segmented/build.sh "$profile"
      elf="target/$profile/thumbv6m-none-eabi/release/segmented-sim" ;;
    *)
      cargo xtask build --board "$profile"
      elf="target/$profile/thumbv7em-none-eabihf/release/purifier" ;;
  esac
  original="$temp/$profile.bin"
  ../sim/comparison/reference.sh "$digest" "$original" "$region"
  prefix="PEMU_$(printf %s "$profile" | tr '[:lower:]' '[:upper:]')"
  export "${prefix}_STOCK=$original" "${prefix}_ELF=$PWD/$elf" "${prefix}_SHA256=$digest"
  export "${prefix}_REGION=$region" "${prefix}_REVISION=$revision" "${prefix}_VERSION=$version"
  log="$temp/$profile.log"
  if ! PEMU_COMPARE=1 cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml \
    --test stock -- --ignored --exact "$profile" --nocapture > "$log" 2>&1; then
    failed=1
    echo "$profile comparison failed"
  fi
  # The test runner may print arbitrary diagnostics. Only publish structured outcomes.
  awk -v id="$profile" '$1 == id && $2 ~ /^(OEM|CANDIDATE|INTENTIONAL_DIFFERENCE|OEM_UNEXPECTED_FAIL|EMULATOR_UNCERTAIN|CANDIDATE_FAIL|version=[0-9]+)$/ {print}' "$log"
  if ! grep -q '^test result: ok. 1 passed; 0 failed;' "$log"; then
    echo "$profile expected exactly one passing comparison"
    failed=1
  fi
  rm -f -- "$original" "$log"
done < ../sim/comparison/purifiers.txt
exit "$failed"
