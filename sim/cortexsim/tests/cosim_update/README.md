# MCU update through the CortexSim stdio server

These tests connect the stock application stand-in and the development
purifier firmware to the radio's `update-host` process. Both processes run
locally under the test's virtual clock. The tests use no manufacturer
binaries, radios, devices or production signing keys.

Build the current repository's [bootloader and stock application stand-ins](../../../standin/README.md#local-build-and-tests).
Use the stand-in that waits for the final EOT acknowledgement to finish
transmitting before reset. Build this repository's [board server](../../../../docs/simulation/paired-controllers.md#start-the-board-server)
and the ESP32 repository's `sim/e2e/build-host.sh` helper. Build an unsigned
3H application in this repository and sign it with the companion's usual
development signing tooling. Supply the complete signed distribution file
and the uncompressed **public** point used to verify it. Legacy MSIG v1 and
MSIG v2 are both usable with a radio helper that supports the chosen format.
The test calculates expected flash bytes from the signed file. The radio
helper receives the original package and verifies it before transfer.

Run from `sim/cortexsim` with these inputs:

| Variable | Required input |
| --- | --- |
| `CORTEXSIM_COSIM` | Path to `release/ambassador-cosim` or the reference protocol-1 server |
| `PEMU_E2E_STANDIN_DIR` | Directory containing `boot-standin` and `stock-app-standin` ELF files |
| `PEMU_E2E_APP_SLOT` | Signed development package for the 3H application |
| `PEMU_E2E_APP_KEY` | File containing the 130 hex characters of the public point, or those characters |
| `PEMU_E2E_HOST` | Path to the radio `update-host` test executable |

```sh
cargo test --locked --release --test cosim_update -- --ignored --nocapture
```

The cases are explicitly ignored by default. An explicit run with missing
inputs fails and lists each missing variable. Protocol 1 identifies itself
through `hello`. The client prefers the current product identifier `mb3`
and uses `3h` when the older server advertises that selector alone.

- Upgrade checks two result lines, a completed transfer, exact app primary
  and staging contents, service 91, a reported version, and a radio boot
  verdict.
- Downgrade checks one result line, a set update flag during transfer,
  completed transmission, exact stand-in primary and staging bytes,
  polling at the native vector address, and the radio's observed verdict.
- Both directions measure the longest UART silence between timestamped bytes
  after transfer completion. The simulated flash copy must exceed three
  seconds.
- A round trip installs the candidate, restores the stand-in and reinstalls
  the candidate without cycling power. Every leg requires the final UART
  acknowledgement, correct slot bytes and a running application.
- A power cut during transfer verifies the interrupted sender, unchanged
  working application, incomplete staging, and successful retry.
- A power cut at a trapped primary-slot write verifies an incomplete primary,
  valid staging, recovery to the exact candidate and unchanged bootloader.
- Every case checks that the bootloader and the bytes adjacent to the mode
  flag remain intact.

The cases model the existing synthetic loader and radio. The observed
conditions do not qualify physical flash copy or recovery. The separate
paired radio suite provides the stricter upgrade identity/confirmation gate.

Adapted from `tools/test_cosim_update.py` and the stdio client at CortexSim
revision `72932f296ee5d24aa9073d542d4b685ed753e706`. See
[the original MIT license](../../CortexSim-LICENSE).
