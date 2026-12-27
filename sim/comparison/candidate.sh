#!/usr/bin/env bash
# Public PR checks use the same factory-radio oracle, without OEM inputs.
set -euo pipefail
cd "$(dirname "$0")/../../mcu"
export XTASK_LOCKED=1 PEMU_UART_CANDIDATE=1
source ../sim/comparison/build.sh
for profile in "${@:?specify at least one profile}"; do
  build_candidate "$profile"
  log=$(cargo test --release --locked --manifest-path ../sim/cortexsim/Cargo.toml \
    --test stock -- --ignored --exact "$profile" --nocapture --test-threads=2 2>&1) || {
    printf '%s\n' "$log"
    exit 1
  }
  printf '%s\n' "$log"
  grep -q '^test result: ok. 1 passed; 0 failed;' <<< "$log"
  for network in cloud offline; do
    grep -q "^$profile CANDIDATE UART PASS network=$network " <<< "$log"
  done
done
