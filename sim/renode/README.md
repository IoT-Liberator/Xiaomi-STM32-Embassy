# Run the purifier boards in Renode

The [simulation guide](../../docs/SIMULATION.md) explains what the models
can establish. Tests use virtual time, synthetic peripherals and a
[MIIO serial peer](tests/MiioHost.py). Run Renode locally on the integration
branch. See [local validation](../../docs/LOCAL_VALIDATION.md) for toolchain
setup and [CI coverage](../../docs/CI.md) for the automated checks.

## Run a board

Use Renode 1.16.1 and an active Python 3.11 virtual environment. From the
repository root, install the [Robot dependencies](requirements.txt) and
the 3H log decoder if needed.

```sh
python3 -m pip install --require-hashes --no-deps -r sim/renode/requirements.txt
cargo install defmt-print --locked --version 1.2.0
```

Set `RENODE_TEST` to the `renode-test` executable if it is outside `PATH`
and `/opt/renode/renode-test`. `DEFMT_PRINT` overrides the log decoder path.
Choose one command below, or run them in sequence from the repository root.

```sh
(cd mcu && cargo xtask sim)
(cd mcu && cargo xtask sim --board meb1)
(cd mcu && cargo xtask sim --board mb5)
(cd mcu && cargo xtask sim --board vb4)
(cd mcu && cargo xtask sim --board za1)
```

| Product | Platform | MIIO / particles | Reports relative to this directory |
| --- | --- | --- | --- |
| 3H, default `mb3` | [AC-M6-B01](platforms/ac-m6-b01.repl) | USART1 / USART6 | `results/` and suite subdirectories |
| Elite `meb1` | [Elite](platforms/meb1.repl) | USART1 / USART2 | `results/meb1/` |
| 4 `mb5` | [4](platforms/mb5.repl) | USART1 / UART4 | `results/mb5/` |
| 4 Pro `vb4` | [4 Pro](platforms/vb4.repl) | UART4 / USART2 | `results/vb4/` |
| Smartmi `za1` | [Smartmi](platforms/za1.repl) | USART2 / UART4 | `results/za1/` |

The [runner](../../mcu/xtask/src/sim.rs) builds a release ELF and launches
Robot Framework. Extra `renode-test` arguments go after `--`. For the 3H
interactive monitor, build the simulation ELF and open the [machine
script](ac-m6-b01.resc) from the repository root.

```sh
(cd mcu && cargo xtask build --sim --release)
renode sim/renode/ac-m6-b01.resc
```

The script loads the 3H ELF, selects its startup vectors at `0x0800C200`
and leaves execution under monitor control. The Robot suites add their
own host traffic and assertions.

## Elite, 4, 4 Pro and Smartmi

The [product runner](../../mcu/xtask/src/product.rs) checks the board marker,
vector table and memory regions. It builds and verifies the selected
[transfer format](../../docs/IMAGE_FORMAT.md), then writes the extracted
payload to `results/<board>/verified-payload.bin`. The [product suite](tests/products.robot)
creates a fresh machine for each of three scenarios.

1. Boot the ELF, establish MIIO, select Sleep and compare timer registers,
   display traffic, saved settings and contact stops. On 4 and 4 Pro the
   filter door and top grille emit distinct events.
2. Feed H44 sensor frames while MIIO is active. Check Elite touch and the
   coarse-index calculation, 4 family Favorite settings and 4 Pro aliases,
   or Smartmi gestures, gas readings and humidity compensation.
3. Load the verified payload directly at the product vector address, restore
   saved power and offer `down update_fw`. Check that the motor stops, the
   sampled flash word at `0x08008000` is unchanged and no second model
   announcement appears. These targets remain in update hold until reset.

The four machines use [synthetic device responses](models/ProductDevices.cs).
The RFID stub reports an unrecognised reader. Display checks count data
bytes. Smartmi also checks the command prefix, I²C timing registers and
[DMA completion](models/ProductDma.cs). The [board register probe](../../mcu/boards/purifier-ports/PORTS.md)
covers additional pin, timer, feedback and interrupt behaviour. None of the
four scenarios runs a manufacturer bootloader.

## 3H suites

| Topic | Robot suites | What to inspect |
| --- | --- | --- |
| Startup | [Smoke](tests/smoke.robot), [handoff](tests/handoff.robot), [boot attempts](tests/bootattempt.robot) | Startup and runtime vectors, clocks, pins, log output, inherited state, healthy mark and recovery |
| Motor | [Safety](tests/safety.robot), [fault injection](tests/fault.robot) | Door response, stall retries, latch, clock gating, missing supervisor ticks and faults before and after the healthy mark |
| Host | [Link](tests/link.robot), [events](tests/events.robot), [update](tests/update.robot) | MIIO identity, [service 91](../../docs/MIIO_EXTENSIONS.md), host loss, door events, stall mask, update flag and reset request |
| Sensing | [Particles](tests/pm.robot), [climate](tests/climate.robot) | Frame integrity, freshness, recovery, Auto demand and interlocks during a sensor flood |
| Storage | [EEPROM](tests/nv.robot), [filter](tests/filter.robot) | Two-pass reads, delayed start, bad images, wear rates and exhausted filters |
| Panel | [Button](tests/button.robot), [touch](tests/touch.robot), [input](tests/input.robot), [buzzer](tests/buzzer.robot), [display](tests/display.robot) | Key timing, lock and reset gestures, tones, panel startup, pixel comparisons, pairing and identify |
| AutoCurve | [Curve](tests/curve.robot) | [Forced simulation](../../docs/AUTO_CURVE.md) with synthetic anchors and MIIO curve writes |

The standard 3H run also builds variants for unknown motor parameters,
fault injection and the optional brake. Both brake configurations exercise
motor and fault behaviour. The [3H end-to-end update suite](tests/e2e_update.robot)
runs separately with the ESP32 companion. See [end-to-end simulation](../../docs/END_TO_END_SIMULATION.md)
for its setup.

## 3H mutation tests

Run the whole suite, one named change or a numbered group from `mcu/`.

```sh
cargo xtask sim-mutants
cargo xtask sim-mutants --only mutant-button-no-debounce
cargo xtask sim-mutants --shard 1/4
```

The runner checks the relevant baseline suites, then builds each selected
variant. It checks `robot_output.xml` for the expected failing test and
message. A setup error cannot establish that the test detected the change.
Results are under `results/mutants/baseline/` and `results/mutants/<variant>/`.
`--only` accepts comma-separated names and cannot be combined with `--shard`.
