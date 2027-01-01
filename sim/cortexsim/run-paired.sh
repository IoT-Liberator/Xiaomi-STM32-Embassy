#!/usr/bin/env bash
# Launch the companion's 3H host update scenarios against this MCU application
# and board server. The third checkout supplies the radio’s pinned image fixtures.
# Usage: sim/cortexsim/run-paired.sh ESP32_ROOT CORTEXSIM_ROOT FIXTURE_ROOT [-k downgrade]
# Supply Git checkouts with revision metadata. The radio launcher builds
# its own temporary test package. No device is used.
set -euo pipefail

if [[ $# -lt 3 ]]; then
    echo "Usage: $0 ESP32_ROOT CORTEXSIM_ROOT FIXTURE_ROOT [test options]" >&2
    echo "  ESP32_ROOT supplies the radio host and CORTEXSIM_ROOT the component simulator." >&2
    echo "  FIXTURE_ROOT supplies the pinned stock image packer. This checkout supplies the MCU and loader substitute." >&2
    exit 2
fi
radio=$(cd "$1" && pwd -P)
export CORTEXSIM_ROOT MCU_ROOT AMBASSADOR_ROOT MCU_APP_ROOT
CORTEXSIM_ROOT=$(cd "$2" && pwd -P)
# MCU_ROOT supplies only the fixture packer imported by the companion.
MCU_ROOT=$(cd "$3" && pwd -P)
shift 3
# The server, MCU under test and loader substitute all come from this checkout.
AMBASSADOR_ROOT=$(cd "$(dirname "$0")/../.." && pwd -P)
MCU_APP_ROOT=$AMBASSADOR_ROOT
export MCU_STANDIN_ROOT="$AMBASSADOR_ROOT"
export CORTEXSIM_REVISION AMBASSADOR_REVISION
CORTEXSIM_REVISION=$(git -C "$CORTEXSIM_ROOT" rev-parse HEAD)
AMBASSADOR_REVISION=$(git -C "$AMBASSADOR_ROOT" rev-parse HEAD)
cd "$radio"
exec ./sim/cortexsim/run.sh "$@"
