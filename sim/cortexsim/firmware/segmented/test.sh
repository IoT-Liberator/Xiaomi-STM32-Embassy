#!/usr/bin/env bash
# Exercise every packed segment application through the ordinary scenario runner.
set -eu
cd "$(dirname "$0")/../../../../mcu"
selectors=$(cargo --locked xtask catalogue --selectors --adapter polled)
while IFS= read -r board; do
  cargo xtask sim --board "$board"
done <<< "$selectors"
