# MCU Rust workspace

`crates/` contains host-testable protocols, drivers and control logic, `boards/` the BSP, `apps/` firmware binaries, and `xtask/` development commands. Set `XTASK_OFFLINE=1` or pass `--offline` to xtask for offline cargo operations.

Set `XTASK_LOCKED=1` or pass `--locked` to require the existing Cargo lockfile for dependency-resolving operations.

## 3H flash and build options

| Sector(s) | Address | Size | Use |
|---|---|---|---|
| 0–1 | 0x0800_0000 | 32 KiB | Stock bootloader, untouched |
| 2 | 0x0800_8000 | 16 KiB | Stock mode flag; untouched except through the stock-defined update entry |
| 3–5 | 0x0800_C000 | 208 KiB | Primary slot: 512-byte stock header and app at 0x0800_C200 |
| 6–7 | 0x0804_0000 | 256 KiB | Stock-format staging slot |

RAM starts at 0x2000_0000 and is 256 KiB. The application release budget is 200 KiB, which leaves 7.5 KiB of the 207.5 KiB primary slot free.

| Feature | Crate | Meaning |
|---|---|---|
| `rtt` | app-3h | Default RTT logger |
| `sim` | app-3h, board-3h | Renode USART2 defmt logger and simulation-only parameters; mutually exclusive with `rtt` |
| `sim-params-unknown` | app-3h | Simulation-only S7 variant with absent motor parameters; requires `sim` |
| `fan-brake` | app-3h, board-3h | Enable optional PC2 brake stop; unknown hardware polarity prevents running |
| `hal` | board-3h | Enable hardware initialization: stock clock tree (HSE 16 MHz, PLL 56 MHz) and the PINMAP pins |

Run from `mcu/`:

- `cargo xtask build [--release] [--sim]`: build firmware; sim builds only the app separately.
- `cargo xtask size [--budget-kib N]`: build release ELFs and check flash bounds and app budget.
- `cargo xtask fmt [--check]`: format or check formatting.
- `cargo xtask lint`: run host and firmware clippy checks.
- `cargo xtask test`: run host tests.
- Lint covers brake firmware variants; test covers the brake board feature; faults checks both default and brake release ELFs.
- `cargo xtask sim [-- extra-args]`: run the Renode smoke, safety, link, PM and fault suites, including the unknown-parameters S7 variant.
- `cargo xtask sim-mutants`: require the baselines to pass and registered simulation mutants to fail their named tests.

TIM2 is the Embassy time driver; TIM5 CH2 supplies the fan clock. See `../sim/renode/README.md` for prerequisites.

## Selecting a board

See [product profiles and shared drivers](../docs/rust-rewrite/PURIFIER_PROFILES.md) for the application boundaries and measured 3H builds.

The default is `mb3`. For `meb1`, `mb5`, `vb4` or `za1`, the selector links
[app-purifier](apps/app-purifier/src/main.rs) with exactly one
[board binding](boards/purifier-ports/PORTS.md). These are simulator builds
even without `--sim`. Use separate invocations so that Cargo keeps mutually
exclusive MCU features apart. `check-board` checks the pin traits alone.

```sh
export XTASK_LOCKED=1
for board in meb1 mb5 vb4 za1
do
    cargo xtask lint --board "$board"
    cargo xtask build --board "$board" --release
    cargo xtask size --board "$board"
    cargo xtask pack --board "$board"
    cargo xtask verify --board "$board" "target/pack/$board.sim.bin"
    cargo xtask sim --board "$board"
done
```

The optimized ELF is `target/sim-<board>/thumbv7em-none-eabihf/release/app-purifier`.
The linker uses the simulator map in [slot-image](crates/slot-image/src/product.rs).
`pack` checks the linked model, vector table, reset entry and segment ranges.
`verify` accepts a local file and checks the selected envelope, checksums and
initial vectors. The 4 and 4 Pro have identical envelopes. A raw transfer
alone cannot distinguish their pinouts. Never use a 3H boot flag, slot
or update procedure on another board. There is no default hardware runner.

## 3H link to the ESP32

Stock MIIO on USART1, plus service 91 for a host that probes it: [MIIO_EXTENSIONS.md](../docs/MIIO_EXTENSIONS.md),
[LINK_SERVICE.md](../docs/rust-rewrite/LINK_SERVICE.md). The simulation-only `sim-curve-forced` feature turns the
curve on with a synthetic EEPROM for host end-to-end tests.

Never flash from automation. The optional 3H runner configuration in `boards/board-3h/runner.toml` writes only the primary slot region; an image without the stock 512-byte header will not boot. The experimental `boot-3h` target remains a placeholder. Never package or flash it.

## eeprom-3h

Typed, byte-preserving model of the settings EEPROM as laid out by stock v17 (`crates/eeprom-3h`, layout in
`docs/rust-rewrite/EEPROM_LAYOUT.md`). Pure data, no I/O. `cargo xtask test` runs its unit and property tests; the
captured-image tests additionally run when the private evidence bundle is present (`AP3H_EVIDENCE_DIR`, or a `.evidence/`
directory above the crate) and otherwise print a `SKIP:` line and pass.

The simulation also runs separate `fan-brake` safety and fault-injection variants. The fan model exposes `BrakeEnabled`, `BrakeActiveLow`, `BrakeLevel`, `BrakeAsserted`, `BrakeEdges`, `LastBrakeAssertVirtualUs`, `LastBrakeReleaseVirtualUs`, and `BrakeOrderViolations` for checking PC2 and its ordering with TIM5.
