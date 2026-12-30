#!/usr/bin/env bash
# Exercise every packed segment application through the ordinary scenario runner.
set -eu
cd "$(dirname "$0")/../../../../mcu"
for board in mb4 mb4a rmb1; do
  cargo xtask sim --board "$board"
done
