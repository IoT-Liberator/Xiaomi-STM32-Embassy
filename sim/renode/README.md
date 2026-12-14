# Renode simulation

Install Renode 1.16.1 and its Robot dependencies (`pip install --require-hashes --no-deps -r sim/renode/requirements.txt`), plus `defmt-print` 1.2.0. For the 3H, from `mcu/` run `cargo xtask sim` for smoke, normal safety, link, PM sensor, the separately built unknown-parameters S7 variant, and the fault-injection suite (panic, undefined instruction, unexpected interrupt, direct HardFault entry with exhausted MSP, supervisor panic and door-open recovery), and `cargo xtask sim-mutants` to require attributable failures for the registered fault, door, stall, tach, link, level, PM checksum and PM stale mutants. Set `RENODE_TEST` or `DEFMT_PRINT` to override executable paths. Reports are in `sim/renode/results/`, mutant reports under `mutants/`.

## Four additional purifier emulators

From `mcu/` run `cargo xtask sim --board meb1` for Elite, `mb5` for the 4,
`vb4` for the 4 Pro or `za1` for Smartmi. Each invocation builds a release
ELF and stores its report under `sim/renode/results/<board>/`. Run Renode
locally during integration. The [Robot suite](tests/products.robot) uses
three fresh machines per board.

1. Boot the ELF, establish MIIO on the product UART, select Sleep and check
   the actual timer registers, display traffic, EEPROM writes and contact
   stops. The 4 and 4 Pro distinguish the filter door and top grille.
2. Feed H44 bytes while MIIO is active. Exercise the Elite layout bit and
   touch controller, the 4 family Favorite values and the Pro aliases, or
   Smartmi gestures, TVOC and humidity compensation.
3. Build a transfer from ELF load segments, verify it, extract the payload
   and load it with `LoadBinary` at the product vector address. Start with
   saved power enabled. A simulated update request stops the fan and leaves
   the MCU in hold until reset. There is no bootloader in these four tests.

[MiioHost](tests/MiioHost.py) answers as a serial peer. The [device models](models/ProductDevices.cs)
provide synthetic sensor readings and count display bytes. The RFID stub
reports an absent reader. The Elite platform routes PA5 to EXTI5 separately
from PB5 fan PWM. The GD32 model supplies RCC readiness and explicit timer
frequencies. [Smartmi DMA](models/ProductDma.cs) forwards channel 5 bytes
to SPI2 and signals transfer completion. It approximates wire time and
omits bus arbitration. Use the independent [register probe](../../mcu/boards/purifier-ports/PORTS.md)
for pin mux, PWM polarity, feedback counts and interrupt checks.

## 3H platform and suites

The interactive entry point is `renode sim/renode/ac-m6-b01.resc` after `cargo xtask build --sim --release`. The script compiles `models/FanModel.cs`, `models/PmsModel.cs` and `models/Sht3xModel.cs` before loading the platform. The model watches 32-bit TIM5 CR1, CCER, PSC, and ARR writes (its shadow is cross-checked against the timer registers every 1 ms; the suites require zero mismatches) and drives PA0 FG. Its constructor takes `timerBase`, `timerFrequency`, and `channel` (default 2); it exposes `Stalled`, `SpinUpMs`, `FgPerClockNumerator`, `FgPerClockDenominator`, `ClockHz`, `RunEpisodes`, `FgPulses`, `LastStartVirtualUs`, `LastStopVirtualUs`, `LongestRunUs`, and `NowVirtualUs`, plus `PulseFG` for injected pulses. The microsecond timestamps share the emulation-time origin; watchpoints count even sub-millisecond run episodes. The owner measured the first start at 55.035 ms and EXTI-path door reaction at 102 µs. PB4 is an active-high door button. `SpinUpMs=100` and FG/clock ratio 1/10 are simulation placeholders, not measurements. The model requires both CEN and CC2E; their stored values were verified in Renode 1.16.1. Inputs are wired directly to both GPIO and EXTI because the GPIO model does not forward input changes to EXTI; SYSCFG port selection needs hardware verification. Tests use virtual time. Door closure is sampled qualification: short open pulses can be missed, and gaps over 20 ms restart qualification.

The T/RH model answers on I2C1 at address 0x44 with scriptable values; the `climate.robot` suite checks telemetry, CRC rejection, the silent-sensor fault and the restart of the measurement (docs/rust-rewrite/DRIVER_TH.md).

The PMS model feeds USART6 with scriptable, paced frames. The `pm.robot` suite checks telemetry, Auto steps, stale and corrupt frames, parser recovery, Manual mode, and door safety during a sensor flood. Timing and freshness are placeholders pending WP-0.4; see `docs/rust-rewrite/DRIVER_PMS.md`.

The firmware runs from the PLL at 56 MHz (HSE 16 MHz) and every timer counts at 56 MHz; TIM2 is the Embassy time driver and TIM5 CH2 generates the fan clock. The USART2 defmt transport is simulation-only. GPIO EXTI counting may miss closely spaced tach pulses; physical stop behavior and all motor parameters require WP-0.4 bench work. No physical safety claim follows from simulation alone.

Renode delivers UDF as UsageFault rather than escalating it, and does not fault stack accesses below RAM. The HardFault test jumps directly to its handler; it does not simulate exception entry or a real stack overflow. See `docs/rust-rewrite/FAULT_STOP.md`.

The `events.robot` suite covers reliable door and fault events. The door-event-dropped and auto-no-hysteresis mutants are checked against their named scenarios.

The simulation also runs separate `fan-brake` safety and fault-injection variants. The fan model exposes `BrakeEnabled`, `BrakeActiveLow`, `BrakeLevel`, `BrakeAsserted`, `BrakeEdges`, `LastBrakeAssertVirtualUs`, `LastBrakeReleaseVirtualUs`, and `BrakeOrderViolations` for checking PC2 and its ordering with TIM5.

The deadline tests run in both fault builds; the three deadline mutants must fail their named tests.
See [SUPERVISOR_DEADLINE.md](../../docs/rust-rewrite/SUPERVISOR_DEADLINE.md).

The `bootattempt.robot` suite checks the boot-attempt stage (docs/rust-rewrite/BOOT_ATTEMPT.md): count, healthy mark, return to a stand-in loader.

The `handoff.robot` suite presets the bootloader hand-off and checks startup; the `mutant-handoff-not-cleaned` variant must fail the startup test.

The `Ee24Model` supplies an 8192-byte settings EEPROM for `nv.robot`, which checks verified reads, faults and the absence of writes. It does not model NACK or write-cycle time, and its read pointer does not advance because the master’s consumption is unknown. Absence cannot be simulated; an absent device would read 0xFF, covered by the blank-image test.

The `Ssd1327Model` sits on SPI2 with D/C on PB14 and keeps the controller's 128×128 4-bit RAM and state; `display.robot` uses it. See [DRIVER_OLED.md](../../docs/rust-rewrite/DRIVER_OLED.md).

The `buzzer.robot` suite samples TIM8 for identify, button, update and fan behavior; `fault.robot` checks fault silence in both stop variants.

The `e2e_update.robot` suite is separate from `cargo xtask sim`: `sim/e2e/run.sh` builds what it needs and runs it.
It joins the ESP32's update code (host build) to this machine through USART1 on a socket terminal, starts the
machine from a stand-in bootloader and follows resets (docs/rust-rewrite/END_TO_END_SIMULATION.md). It loads
`models/FlashEraseFix.cs`, a repair for the sector erase of this Renode release, and `models/WriteTrap.cs`, which
stops the processor in the middle of the bootloader's copy for the power-cut test (SIMULATION.md).
