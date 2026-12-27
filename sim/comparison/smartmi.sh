#!/usr/bin/env bash
# Called by run.sh in the trusted workflow. Use the same private directory,
# fetcher and cleanup as the purifier comparisons. No private inputs in CI for PRs.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../../mcu"
temp=${1:?private temporary directory}
manifest=../sim/cortexsim/Cargo.toml
example=smartmi-reference
candidate=candidate_satisfies_every_shared_radio_oracle
log="$temp/smartmi-candidate.log"

# The candidate must meet the oracle even for an expected OEM failure.
# Compile before retrieving a single reference. Only the provider needs
# the private directory name.
provider=${OEM_REFERENCE_DIR:?set the private input directory}
unset OEM_REFERENCE_DIR
cargo test --manifest-path "$manifest" --release --locked --example "$example"
cargo build --manifest-path "$manifest" --release --locked --example "$example"
if ! cargo test --manifest-path "$manifest" --release --locked --test fan_humidifier -- \
    --exact "$candidate" > "$log" 2>&1 ||
    ! grep -q '^test result: ok. 1 passed; 0 failed;' "$log"; then
  echo 'Smartmi CANDIDATE_FAIL'
  exit 1
fi
echo 'Smartmi CANDIDATE PASS'

status=0
while IFS=$'\t' read -r selector model region version digest _ || [[ -n $selector ]]; do
  [[ $selector != selector ]] || continue
  original="$temp/smartmi.bin"
  if ! OEM_REFERENCE_DIR="$provider" ../sim/comparison/reference.sh "$digest" "$original" "$region"; then
    echo "$model $version reference unavailable or invalid"
    rm -f -- "$original"
    status=1
    continue
  fi
  # The adapter verifies both pins before boot and emits only fixed labels,
  # public metadata and diagnostic counts. A known OEM exception returns 0.
  report="$temp/smartmi-$selector.txt"
  result=0
  SMARTMI_RESULT_FILE="$report" ../sim/cortexsim/target/release/examples/"$example" \
    "$selector" < "$original" > /dev/null 2>&1 || result=$?
  rm -f -- "$original"
  # Do not forward dependency diagnostics, even if a simulation panics.
  if [[ ! -s $report ]]; then
    echo "$model $version comparison stopped without a report"
    status=1
    continue
  fi
  cat "$report"
  rm -f -- "$report"
  case $result in
    0) ;;
    2) if [[ $status == 0 ]]; then status=2; fi ;;
    *) status=1 ;;
  esac
done < ../sim/comparison/smartmi/pins.tsv
exit "$status"
