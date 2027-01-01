# Smartmi reset and fault simulation

The [runner](../../tests/fan_humidifier/boot.rs) starts a CortexSim STM32F030C8 at the reset
vectors in flash. A six-instruction handoff masks interrupts, loads the
application stack pointer and branches through the application's Thumb entry.
The [probe](src/boot.rs) copies the 48 application vectors into SRAM, selects
`SYSCFG.CFGR1.MEM_MODE = 3` and uses the SRAM alias at address zero for
exceptions. The modeled ARMv6-M core has no VTOR.

The runner supplies both tables and the handoff in the simulated memory of
each test. The [linked ELF](probe.x) contains neither table and has no loader,
update header or packaging path. The probe exercises the new application.
The reference bootloader was absent from the source corpus.

## Evidence and assumptions

The table records the initial offline observations. The [current comparison](../../../comparison/smartmi/README.md)
models the I²C own-address register and sub-second RTC alarms. The remaining
fan diagnostics concern reserved timer words.

| Reference | Revision | Observed in offline application startup | First strict stop in the reference run |
| --- | --- | --- | --- |
| CA4 | 0017 | 48 vectors copied, SRAM alias, 48 MHz | GPIOC mode register read with clock disabled |
| ZA3 | 0013 | Same | I2C2 own-address configuration |
| ZA4 | 0013 and 0014 | Same | I2C2 own-address configuration |
| ZA5 | 0018 and 0024 | Same | I2C2 own-address configuration |

The reference runs started directly from the application vectors at
`0x08002000`. The loader's actual clocks, checks and handoff remain unknown.
Enabling GPIOC in the simulated handoff let the CA4 reference run past the
first stop. The fan reference runs needed diagnostic continuation through
unsupported peripheral accesses. These results establish a comparison
boundary. All candidate scenarios require an empty CortexSim strict-error log.

The test harness supplies a full 8 KiB model SRAM and a stack top of
`0x20002000`. This is a choice for the probe. It does not identify the fitted
MCU or the original loader's stack. The radio startup selects 48 MHz from
HSI/2 × 12. The radio clock in the mailbox advances only under test control.
A separate simulated LSI clock drives the independent watchdog.

## Address ranges in the simulator

| Inclusive addresses | Owner and contents |
| --- | --- |
| `08000000–08001fff` | Host reset vectors, handoff and injection sites |
| `08002000–080020ff` | Host application vectors and padding |
| `08002100–0800ffff` | Probe ELF load segments |
| `20000000–200000bf` | 48 vector words copied on each reset |
| `200000c0–200000ff` | Probe reset signature, count, RCC flags, active and previous exception, previous probe status |
| `20000100–200001bf` | Simulation mailbox including selector, time, status, sample request and peer data |
| `200001c0–200001ff` | 64-byte stack guard |
| `20000200–20001fff` | Descending stack, 7,680 bytes |

A system reset preserves SRAM. The probe clears the elapsed time, ready word
and pending sample before dispatching by selector. Power-on flags or an invalid
retained signature discard earlier reset notes. The notes never authorize
power. The host checks a complete new model-specific handshake after restart.

## Watchdog and negative controls

The probe starts the IWDG after vector remapping. Its 1,280 ticks at a modeled
40 kHz divided by four give a 128 ms timeout. A complete 512-byte 8N1 reply
takes about 44.5 ms at the modeled USART1 divisor. The application refreshes
the watchdog at the end of each main-loop pass. These are simulation settings.
The original watchdog configuration and physical oscillator tolerance need
bench evidence.

The [boot tests](../../tests/fan_humidifier/boot.rs) check both sides of the handoff. A bad
Thumb entry or an undefined instruction before remapping reaches the loader
trap, before watchdog startup. A later HardFault or unexpected IRQ31 reaches
the application trap and records its exception number. In the latter cases
the runner waits for an actual IWDG reset request before applying a system
reset with the watchdog cause. It also stalls the main loop while a power
command's final byte is in flight, checks that the partial command is lost,
and verifies recovery from an unknown selector. An idle main loop must keep
running even while the mailbox clock stands still.

The runner paints the stack once, preserving the pattern through resets.
It checks the guard after exchanges and includes a negative control that
deliberately damages the guard. The reported headroom is the contiguous
untouched region below the deepest observed write. Unwritten stack allocations
and data matching the paint can escape that measurement. It is not a bound on
all possible execution paths.

From `mcu/`, with `thumbv6m-none-eabi` installed, run the boot cases or the
whole suite with per-instance stack measurements.

```sh
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test fan_humidifier boot::
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test fan_humidifier -- --nocapture
```

The simulator cannot validate real bootloader compatibility, brownout
retention, power sequencing or mechanical safety. None of these tests
configures an actuator.
