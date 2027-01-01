# Particle diagnostics on simulated OLED controllers

Run `bash sim/cortexsim/firmware/particle-diagnostics/test.sh` from the repository root.
It builds a single SRAM-only ARM ELF, checks both sides of the test with
Clippy and runs [the five profile scenarios and the startup test](../../tests/particle_diagnostics.rs).

The CortexSim peer loads the probe on each profile's simulated MCU. The peer
supplies reset vectors, a startup marker and the product ID. The
[probe](src/main.rs) reads the [board recovery policy](../../../../mcu/boards/purifier-boards/src/lib.rs)
and instantiates the production [diagnostics monitor](../../../../mcu/crates/particle-diagnostics/src/lib.rs)
and [particle driver](../../../../mcu/crates/drivers/pms/src/driver.rs).
The linker reserves the first KiB of SRAM for vectors and the
[test mailbox](src/mailbox.rs). There are no flash segments, radio handler,
peripheral writes, installer or loader entry.

The peer passes a temporary local grant separately from the service 91
request bytes. It checks rejection of radio writes, repeated and conflicting
requests, capture fragmentation, arbitrary and malformed replies, abort,
expiry, update preemption, missing replies, identification, Wake, qualified
pulse durations, overflow and sensor changes. The test clock and UART
completion events are explicit inputs. The assertions cover protocol state
and requested line levels. They cannot establish GPIO timing, actual UART
delivery, motor scheduling or LAN authentication.

The [shipping radio link](../../../../docs/protocols/service-91/particle-diagnostics.md) still
carries no trusted local grant. No build of an installable image depends
on this test package.
