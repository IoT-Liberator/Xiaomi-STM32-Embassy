# CortexSim test migration inventory

The historical source is [CortexSim 72932f29](https://github.com/IoT-Liberator/CortexSim/tree/72932f296ee5d24aa9073d542d4b685ed753e706). Each row links to the original registration or definition at that revision. Product cases sharing a registration line are distinguished by profile. Current paths are relative to [the simulator crate](../../). A target and qualified test name identify a registered scenario when there is no file path.

| Inventory | Rows | Coverage at the recorded revisions |
| --- | ---: | --- |
| [Purifier integration](purifier-integration.tsv) | 223 | 144 cases with named passes, 39 with a historical difference, 25 verified reference observations and 15 with unavailable inputs |
| [Purifier unit](purifier-unit.tsv) | 65 | 20 migrated or split cases passed, 45 generic cases passed on CortexSim R |
| [Runner and client](runner-client.tsv) | 36 | 10 migrated or consolidated historical cases passed, 26 owned by R with candidate passes |

The totals count original test identities. Multiple original rows can share a current case. The [historical differences](residual-assertions.tsv) table is a cross-reference for 39 of the integration rows already counted above. It records exact current oracles and distinguishes obsolete product behavior from unavailable alternate firmware.

## Comparing the assembly servers

Run the [board server](../../../../docs/simulation/paired-controllers.md#start-the-board-server)
and its predecessor on the same input files. Compare the bytes and timestamps
at each virtual step, including an opening, closing, stalled fan and power cut.
On the eight `8a3937a4` firmware ELFs these observations matched between
`72932f29` and the appliance registry on `a2e2691c`. With one common signed
development package, the four [update scenarios](../../tests/cosim_update/README.md)
passed on both servers. The silent windows after transfer measured 8692.6 ms
for upgrade and 3819.4 ms for return on each. These timings depend on the
particular images used.

## Evidence and boundaries

- **Historical inputs.** The original purifier inventory had 288 registered cases. The historical ledger records 253 with inputs and 35 missing inputs. The missing set consists of 24 stock product cases, four stock 3H cases and seven end-to-end loader cases. Five further integration rows require alternate active-brake or unknown-motor-parameter builds for their sole oracle. Those five are tracked separately. Availability of a primary image did not imply every alternate image was present. A synthetic loader result does not fill a stock image or historical transfer requirement.
- **Reference observations.** [The private comparison runner](../../../comparison/run.sh) selects four loader cases for 3H and three transfer cases each for seven other profiles. The separate mb5a reference needs its own approved image. The [observations](../../../comparison/purifiers/observations.rs) ran on a trusted host using the eight manifest inputs and CortexSim 72932f29. All 25 passed. A missing input produces no pass.
- **Boot paths.** Each of the four application receivers exercises three scenarios on both the ELF and the native image. Direct ELF cases have an `elf_` prefix. The 15 s device test also uses the ELF with the default Auto mode and the transfer with fixed speed. Auto can reprogram the timer on each ramp step. The fixture measures every interruption, including pauses before the final step. The fixed-speed test retains the two-start bound.
- **Firmware scenario ports.** The integration runs used [Embassy cc7933b3](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/commit/cc7933b37bfc98e24e156b759843bb1ea5a21c8a), with the original CortexSim revision. Named case results use board-profile ELF or native packed inputs as indicated. Examples include panel bus timing and rendered regions, 3.5 s same-header recovery after malformed particles, the physical fallback ramp after sample expiry, and 17/17 motor safety cases. A 75-case synthetic bootloader run and 6/6 synthetic VB4 loader cases are evidence for their stand-ins.
- **Matched radio lockstep.** The four historical controller profiles, Elite, 4, 4 Pro and Smartmi, passed with [Embassy 6fd4be96](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/commit/6fd4be96d8749ca448b0fef882e4239d08cc4276) ELF. The oracle includes two runs of 400 increments of 20 ms, GET power and PM at step 250, exact model and response, lit display and fan above 100 RPM, and the expected cumulative power cuts. The extended harness also passed across all eight current board profiles on the same firmware revision. The additional four profiles are not historical rows.
- **CortexSim R.** Exact candidate [a2e2691c](https://github.com/IoT-Liberator/CortexSim/commit/a2e2691c578e735b02f9d3115fd5b36b555decda) passed the neutral stdio runner (4/4), generic ELF runner (4/4), and the wrapper's Python client suite (23/23 with zero skips). The neutral fixture is an F412 ELF from `probes/cosim`; runner boot also uses the F030 probe. The client suite has five scripted cases and eighteen neutral-probe cases, including the two shared product/neutral contracts for EEPROM and contacts. These are counts of distinct candidate tests, separate from the historical rows. The runner rows describe limitations of the two historical test names whose stimuli cover fewer conditions. Product-specific loader/update and reference evidence retain their recorded scope and fixtures.
- **Runner and update.** The initial integrated harness passed 28/28 library cases, 5/5 protocol cases and 6/6 VB4 loader cases. The guest update suite passed 4/4 through the original 3H assembly and 4/4 through the Embassy mb3 adapter on the same 6fd4be96 native image and signed lab package. All eight overlapping observations agreed between assemblies, including timed UART. Upgrade silence was 8,684.3 ms and downgrade silence was 3,819.4 ms. These are measurements from the matched run, not new protocol deadlines.

Run named cases from the simulator crate with the fixture type in the table and the [crate's documented setup](../../README.md). For example, use `cargo test --locked --release --test startup -- radio_lockstep_before_and_after_a_power_cut --exact` with the selected profile and its matching ELF. Use `--lib`, `--test cosim_server` or `--test vb4_loader` for the integrated harness suites. Keep the core revision, firmware identity, independent expectations and test fixture type recorded for each comparison.

This inventory covers simulation and host execution on the recorded revisions. Physical qualification and results on other revisions are outside this evidence.
