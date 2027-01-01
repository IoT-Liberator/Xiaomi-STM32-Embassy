#!/usr/bin/env bash
# Run only from a reviewed checkout on an isolated machine. No artifact uploads.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../../mcu"
: "${OEM_REFERENCE_DIR:?set the private input directory}"
: "${TMPDIR:?use a private temporary volume}"
temp=$(mktemp -d "$TMPDIR/comparison.XXXXXXXX")
trap 'rm -rf -- "$temp"' EXIT
export XTASK_LOCKED=1 CARGO_NET_OFFLINE=true RUST_BACKTRACE=0
# Compile before bringing a reference into the temporary directory.
cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml --test stock
# Only 3H has a full, authorized loader capture. The loader tests consume
# the same checked file as the paired scenario, with a freshly packed slot.
toolchain=$(rustup show active-toolchain | cut -d ' ' -f1)
(cd ../sim/standin && cargo +"$toolchain" build --release --locked)
cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml --test bootloader --no-run
source ../sim/comparison/build.sh
failed=0
while read -r profile revision region version digest extra || [[ -n $profile ]]; do
  [[ -n $profile && $profile != "#" ]] || continue
  [[ $profile =~ ^[a-z0-9]+$ && $digest =~ ^[0-9a-f]{64}$ && -z $extra ]] || exit 1
  build_candidate "$profile"
  original="$temp/$profile.bin"
  ../sim/comparison/reference.sh "$digest" "$original" "$region"
  prefix="PEMU_$(printf %s "$profile" | tr '[:lower:]' '[:upper:]')"
  export "${prefix}_STOCK=$original" "${prefix}_SHA256=$digest"
  export "${prefix}_REGION=$region" "${prefix}_REVISION=$revision" "${prefix}_VERSION=$version"
  log="$temp/$profile.log"
  if ! PEMU_COMPARE=1 cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml \
    --test stock -- --ignored --exact "$profile" --nocapture --test-threads=2 > "$log" 2>&1; then
    failed=1
    echo "$profile comparison failed"
  fi
  # The test runner may print arbitrary diagnostics. Only publish structured outcomes.
  awk -v id="$profile" '$1 == id && $2 ~ /^(OEM|CANDIDATE|INTENTIONAL_DIFFERENCE|OEM_UNEXPECTED_FAIL|EMULATOR_UNCERTAIN|CANDIDATE_FAIL|version=[0-9]+)$/ {print}' "$log"
  if ! grep -q '^test result: ok. 1 passed; 0 failed;' "$log"; then
    echo "$profile expected exactly one passing comparison"
    failed=1
  fi
  for network in cloud offline; do
    for side in OEM CANDIDATE; do
      if ! grep -q "^$profile $side UART PASS network=$network " "$log"; then
        echo "$profile $side missing UART pass for $network"
        failed=1
      fi
    done
  done
  # Independent factory observations. Keep assertion output in the private directory.
  suite="observations::companion::$profile::"
  cases=3
  if [[ $profile == mb3 ]]; then
    suite="observations::mb3::"
    cases=4
  fi
  if PEMU_COMPARE=1 cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml \
    --test stock -- "$suite" --ignored --test-threads=1 > "$log" 2>&1 &&
    grep -Eq "^test result: ok\\. $cases passed; 0 failed; 0 ignored;" "$log"; then
    echo "$profile factory observations PASS cases=$cases"
  else
    echo "$profile factory observations failed"
    failed=1
  fi
  if [[ $profile == mb3 ]]; then
    if AP3H_STOCK_FLASH="$original" cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml \
      --test bootloader -- --include-ignored > "$log" 2>&1 &&
      grep -Eq '^test result: ok\. [1-9][0-9]* passed; 0 failed; 0 ignored;' "$log"; then
      awk '/^test result: ok\./ {print "mb3 loader PASS cases=" $4}' "$log"
    else
      echo "mb3 loader comparison failed"
      failed=1
    fi
  fi
  rm -f -- "$original" "$log"
done < ../sim/comparison/purifiers.txt
# Run both families even after a comparison failure. A definite failure
# takes precedence over an unresolved emulator gap (exit 2).
smartmi=0
../sim/comparison/smartmi.sh "$temp" || smartmi=$?
if [[ $failed == 0 ]]; then
  failed=$smartmi
fi
exit "$failed"
