# Rust dependencies

Re-verified against crates.io on 2026-11-11: all versions in SITE_PLAN §5 confirmed current (embassy-stm32 0.6.0, embassy-executor 0.10.0, embassy-time 0.5.1, embassy-sync 0.8.0, defmt 1.2.0, defmt-rtt 1.3.1, panic-probe 1.0.0, cortex-m 0.7.10, cortex-m-rt 0.7.7, postcard 1.1.3, cobs 0.5.1). Checked by the WP-1.1 reviewer with `cargo search` in the build container; `cargo fetch` resolved exactly these versions into `mcu/Cargo.lock`.

| Crate | Exact version | Features | Use |
|---|---|---|---|
| embassy-stm32 | 0.6.0 | stm32f412re, time-driver-tim5, exti, defmt, unstable-pac | BSP; TIM5 provisional pending WP-0.3 fan timer map |
| embassy-executor | 0.10.0 | platform-cortex-m, executor-thread, executor-interrupt, defmt | Tasks |
| embassy-time | 0.5.1 | defmt, defmt-timestamp-uptime | Timers |
| embassy-sync | 0.8.0 | defmt | Planned synchronization |
| defmt | 1.2.0 | default | Logging |
| defmt-rtt | 1.3.1 | default | RTT logger |
| critical-section | 1.2.0 | default | Serialize simulation logger |
| panic-probe | 1.0.0 | print-defmt | Panic handler |
| cortex-m | 0.7.10 | critical-section-single-core | CPU |
| cortex-m-rt | 0.7.7 | default | Runtime |
| stm32-metapac | 21.0.0 | stm32f412re, rt | The PAC embassy-stm32 0.6.0 resolves to; direct dependency of `boot-3h` only, for the F412 interrupt table |
| anyhow | 1.0.104 | default | xtask errors |
| clap | 4.6.7 | derive | xtask CLI |
| object | 0.37.3 | read_core, elf, std (no default features) | xtask ELF inspection |
| postcard | =1.1.3 | no default features | Protocol serialization |
| cobs | =0.5.1 | no default features | Framing |
| serde | =1.0.229 | derive, no std | Message types |
| proptest | =1.12.0 | dev dependency | Property tests |
| serde_json | =1.0.154 | xtask | Vector metadata |
| qrcodegen-no-heap | =1.8.1 | default (no std, no heap) | Pairing QR of the OLED UI (`ui-3h`); MIT |
| libfuzzer-sys | 0.4 | separate fuzz crate and lockfile | Fuzz targets |
| libm | =0.2.16 | no default features | `powf` and `floorf` of the curve formula in `purifier-core` (no `std` on the MCU) |

SITE_PLAN §5 names `arch-cortex-m`; embassy-executor 0.10.0 calls that feature `platform-cortex-m`.

## Findings recorded while bringing the workspace up

- `-Tdefmt.x` is passed from `apps/app-3h/build.rs`, not from `.cargo/config.toml`: `boot-3h` does not link defmt.
- The stock header puts the app at `0x0800_C200`, which is only 512-byte aligned. Cortex-M `VTOR` needs the
  vector table aligned to the next power of two of its size, so every image in the primary slot must use the
  F412 device interrupt table (16 + 97 vectors = 452 bytes). The generic cortex-m-rt table (240 IRQs, 1 KiB)
  fails cortex-m-rt's link-time assertion. `cargo xtask size` shows `.vector_table` = 452 bytes for both ELFs.
- Supply-chain gate (WP-1.5, cargo-deny 0.20.2 / cargo-audit 0.23.0, 2026-11-11): the first pins failed it.
  `anyhow` 1.0.100 → 1.0.104 (RUSTSEC-2026-0190); `object` default features pulled `ruzstd` 0.8.3
  (RUSTSEC-2026-0344), so compression features are off. `object` 0.41.0 is current but changed the ELF
  flag types; the move is a follow-up. RUSTSEC-2026-0110 (`bare-metal` archived, transitive via
  cortex-m 0.7.10) is ignored in `mcu/deny.toml` with the reason recorded there.
