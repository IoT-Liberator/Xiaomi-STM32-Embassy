# Simulation decisions (WP-1.4)

Simulation sends raw defmt frames over USART2 to a Renode file backend and decodes them with `defmt-print`. RTT has no host reader in Renode; semihosting is not used. USART2 requires no GPIO mux in the model and this logger is never enabled in hardware builds.

The firmware sets the stock clock tree (`board_3h::clocks`): HSE 16 MHz, PLL M 8, N 56, P 2, Q 2, SYSCLK 56 MHz, APB1 /2, APB2 /1. The Renode RCC model of the F412 reports HSE and PLL ready, so the HAL bring-up completes without a patch. Renode timers do not follow RCC, so the board model sets TIM2, TIM4, TIM5 and TIM8 (and the fan model) to 56 MHz: TIM2 supplies Embassy time, TIM4 the supervisor tick, TIM5 CH2 the fan clock, TIM8 CH3 the buzzer. `smoke.robot` checks the RCC registers the firmware writes.

`--nmagic` prevents lld from placing an ELF header PT_LOAD at 0x08000000; xtask checks all file-backed load segments to protect the bootloader and mode-flag sectors (S9).

The simulation UART transport (USART2) is simulation-only. The liveness log ("heartbeat N" every 500 ms) has no pin. See `sim/renode/README.md` for the smoke tests.

defmt compiles out every level below `error` unless `DEFMT_LOG` is set, so `mcu/.cargo/config.toml` sets
`DEFMT_LOG=info` (overridable from the environment).

Measured on Renode 1.16.1: the decoded log reads `0.000001 INFO app-3h hello: v0.1.0 proto 0`,
`0.500096 INFO heartbeat 1`, `1.000102 INFO heartbeat 2`.

## Renode 1.16.1: GPIO port inputs do not reach EXTI

On the plain STM32F412 platform, with EXTI IMR and RTSR both `0x11`,
`sysbus.gpioPortA OnGPIO 0 true` sets GPIO IDR bit 0 but leaves EXTI PR at 0;
`sysbus.exti OnGPIO 0 true` sets EXTI PR bit 0. The simulation therefore wires
each modeled input to both its GPIO port and its EXTI line. This bypasses
SYSCFG_EXTICR port selection: that selection must be checked on hardware.

## Renode 1.16.1: a time-driver alarm just after a half-period boundary fires one wrap late

An expected supervisor step at 9.175046 s ran at 9.240580 s, one 65 536 µs
counter wrap late; the door filter's 20 ms sampling-gap rule failed safe and
stopped the fan for 500 ms. The inferred Renode cause is that `next_period()`
enabled CC1IE after a compare instant just beyond a half-period boundary, so
the match was missed until the next counter wrap. The supervisor now uses a
dedicated TIM4 one-pulse compare interrupt rather than the shared alarm queue; the motor executor
uses SPI4 at P6. See [SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md). Thread-mode
timers, including Hello and heartbeat, can still be up to 65.5 ms late in simulation.

Open question: can hardware lose such an alarm if the compare matches before
the overflow handler reads SR?


## Renode 1.16.1: a timer compare value of 0 never matches

Found in WP-2.4f, when the button task's 10 ms polling raised the number of alarms tenfold and
`filter.A Stopped Fan Does Not Wear The Filter` failed in every run of one particular build. The HAL's time
driver programs the low 16 bits of the next alarm time into channel 2 of TIM2. When that value is 0 the
timer model of this release never reports the match (observed in the stalled state: interrupt enabled,
compare register 0, counter wrapping, no interrupt). The driver programs a new alarm only when an alarm fires
or when a task schedules a wake-up earlier than the pending one, so from then on every thread-mode timer
stands still: the filter count, the T/RH polling and the button sampling stopped, while the link task went
on answering because the UART interrupt wakes it. Writing 1 into the compare register from the monitor
brought all of them back. About one alarm in 65 536 asks for the value 0; hardware matches 0 like any other
value (reference manual: the flag is set when the counter matches the compare register).

The suites therefore load `models/CompareZeroFix.cs` (`timefix` in the platform): once per millisecond of
virtual time, if the channel's interrupt is enabled and the compare register holds 0, it writes 1. The alarm
then fires at the next match, at most one counter period late, which is the lateness described above. The
firmware is unchanged. `button.Thread-Mode Timers Survive A Compare Value Of Zero` shows both halves: with
the repair switched off the alarm queue stalls, with it on the timers resume and `Repairs` counts it. If a
later Renode release fixes the timer model, the first half of that test fails and the model can be removed.

What this says about the firmware, independent of Renode: one lost alarm stops all thread-mode timing for
good while the device keeps answering on the link, and nothing detects it (the supervisor has its own timer
and is not affected; the healthy mark only covers the first seconds). This belongs to the watchdog question
(S3).

## PM sensor

`PmsModel` feeds USART6 with paced frames; its PM value, period, header, checksum corruption and silence are scriptable. `pm.robot` covers sensor telemetry, auto demand, freshness, recovery, manual mode and the door interlock during a flood. The checksum and stale mutants are exercised by `cargo xtask sim-mutants`. The model's frame period and the five-second freshness timeout are placeholders pending WP-0.4. See [DRIVER_PMS.md](DRIVER_PMS.md).

The `events.robot` suite covers reliable door and fault events. The door-event-dropped and auto-no-hysteresis mutants are checked against their named scenarios.

The simulation also runs separate `fan-brake` safety and fault-injection variants. The fan model exposes `BrakeEnabled`, `BrakeActiveLow`, `BrakeLevel`, `BrakeAsserted`, `BrakeEdges`, `LastBrakeAssertVirtualUs`, `LastBrakeReleaseVirtualUs`, and `BrakeOrderViolations` for checking PC2 and its ordering with TIM5.

## Door poll test

`S1 Door Open Is Caught By The Poll Without An Edge Interrupt` disables EXTI4 in the NVIC
(ICER0 bit 10), presses the door and requires a stop within 50 ms. EXTI4 remains disabled
and pending in ISPR0 at the end, proving the poll path. It makes no assumption about the
door opening phase: the old >1 ms lower bound after `Run Ms 1` failed on the GitHub x86_64
runner with a correct 1 µs reaction. The other Renode tests were checked and assert only upper bounds.

The `handoff.robot` suite presets the bootloader hand-off and checks startup; the `mutant-handoff-not-cleaned` variant must fail the startup test.

## Renode version

CI and the local container use the Renode 1.16.1 release, pinned by hash. Builds that also call themselves 1.16.1 differ:
the release's STM32 timer model does not store `SMCR` (it reads back 0), later nightly builds do. The fan model therefore
takes the gate configuration from the firmware's write, not from a readback, and does not compare `SMCR` in its
per-millisecond shadow check. When that check fails, the teardown message names the register (`ShadowMismatchMask`).
Do not unpack Renode under a `/tmp/renode-*` path: Renode removes such directories as stale temporary files.

### Update hand-over

`update.robot` exercises the advertised update path, standstill before Ready, abort and timeout recovery, and the flag-sector write and reset request. Renode does not run the stock bootloader, so this does not prove the subsequent firmware transfer or boot. Flash operations are instantaneous in the model and do not establish real-device timing or power-loss behavior.

`Sht3xModel` supplies scripted I2C temperature and humidity frames; `climate.robot` covers readings, CRC, freshness, faults and restart. See [DRIVER_TH.md](DRIVER_TH.md).

The `Ee24Model` supplies an 8192-byte settings EEPROM for `nv.robot`, which checks verified reads, faults and the absence of writes. It does not model NACK or write-cycle time, and its read pointer does not advance because the master’s consumption is unknown. Absence cannot be simulated; an absent device would read 0xFF, covered by the blank-image test.

The `Ssd1327Model` sits on SPI2 with D/C on PB14 and keeps the controller's 128×128 4-bit RAM and state (on/off, contrast, remap, offset, multiplex, window). `display.robot` checks the start-up sequence, compares the boot and pairing screens captured from the model with the goldens of `sim/renode/golden/ui/` pixel for pixel (`OledFrame.py`), checks that a `ShowQr` of another session is refused, and the panel following power and brightness. See [DRIVER_OLED.md](DRIVER_OLED.md).

The `filter.robot` suite covers stored filter values, wear by PM2.5 class, stopped operation and unknown state. `cargo xtask sim-mutants` checks `mutant-filter-counts-stopped`, `mutant-filter-flat-wear` and `mutant-filter-seed-ignored`. See [FILTER_LIFE.md](FILTER_LIFE.md).

The fault suite exercises faults before and after the healthy mark and damaged records. Renode 1.16.1 stops executing after a reset and resets the fan model counters, so its post-reset observations cannot establish stop-before-reset ordering. The packed-image emulator records peripheral writes to check that ordering; direct handler entry does not emulate exception stacking.

After a system reset request Renode 1.16.1 leaves the processor halted with VTOR 0, keeps RAM contents and forgets the ELF's symbols (observed in WP-2.1d). The three-fault scenario in `fault.robot` therefore looks the injection address up once, and after each reset a stand-in for the bootloader selects the slot's table, restores the hand-off state and resumes the processor; the boot-attempt record must have survived the reset by itself (the test fails otherwise, it does not rewrite it). The reset clears the timers and the fan model's counters, so Renode cannot show that the handler stopped the timer before the reset; the write order is checked in the emulator (`test_fault_reset.py`). A halted firmware spins in a delay loop, which Renode executes instruction by instruction: each after-mark fault test costs 8 to 17 s of host time.

`button.robot` checks button events and fan independence; three button mutants exercise debounce, long presses and startup. Select mutants with `cargo xtask sim-mutants --only <name>[,<name>...]`.

## Buzzer

On the pinned release, TIM8 readback 0.5 s after startup was CR1=0x1, CCMR2=0x60, CCER=0x100, PSC=0, ARR=0x1F3F and CCR3=0. BDTR reads zero rather than storing the write, so the tests do not assert it. `buzzer.robot` observes CR1, CCER, ARR and CCR3; this does not establish physical sound or the output stage.

## End-to-end update suite

`e2e_update.robot` is not part of `cargo xtask sim`; `sim/e2e/run.sh` runs it and
[END_TO_END_SIMULATION.md](END_TO_END_SIMULATION.md) describes it. It differs from the other suites in three ways:
the machine starts at its reset vector with a stand-in bootloader in sectors 0–1 (`sim/standin`), USART1 is on a
socket terminal whose other end is the ESP32's update code built for the host, and a reset request is followed
through. Its platform is `platforms/ac-m6-b01-e2e.repl`.

### Renode 1.16.1: no mirror of the flash at address 0

At reset the part reads its stack pointer and reset vector at address 0, where the start of the flash is
mirrored. The model has no such mirror, which is why the other suites find the processor halted with VTOR 0
after a reset request. The end-to-end platform adds 32 KiB of memory at address 0 and loads the bootloader's
sectors there too (they are never written, S9). With it the release logs `Setting initial values: PC = …, SP = …`
after `SYSRESETREQ` and the machine goes on by itself.

### Renode 1.16.1: a sector erase clears too little of sectors 4 and 5

Measured with a marker at both ends of every sector of the plain STM32F412 platform, erasing one sector at a
time through `FLASH_CR`: sectors 0 to 3, 6 and 7 are cleared whole; an erase of sector 4 (64 KiB at
`0x08010000`) clears its first 16 KiB only, and an erase of sector 5 (128 KiB at `0x08020000`) its first part
only (the marker at `0x08024000` is cleared, the one at `0x0803FFFC` is not). The application writes sector 2
alone, so no other suite sees it. A bootloader that erases the primary slot does: the first downgrade in the
end-to-end suite left 47,316 bytes of the longer image behind the shorter one. `models/FlashEraseFix.cs`
watches the processor's writes to `FLASH_CR` and clears the whole of sector 4 or 5 itself; `Repairs` counts
them. The same release also logs `Tried to erase flash, but MER and SER are reset` when `FLASH_CR` is written
with only the lock bit (the erase before it was done), and `Unhandled write … PG` at every write that sets the
programming bit. A bootloader that programs a slot produces tens of thousands of these lines, and writing them
was most of the suite's host time, so the suite sets the controller's log level to errors.

### Catching the middle of the copy

A flash operation takes no virtual time, so the bootloader's copy of an 80 KiB image is over in about a
millisecond and cannot be caught by stepping the clock. `models/WriteTrap.cs` halts the processor at its first
byte write to an armed address; the power-cut test arms it at the middle of the image. A watch on a memory
address does not survive a reset of the machine in this release (armed before the reset, it never fired), so
the test arms it after the bootloader's reset, inside the 100 ms the bootloader waits before it looks at the
slots.

The stand-in images wait with `wfi` between ticks, and the suite sets `emulation SetAdvanceImmediately true`:
without it Renode lets virtual time pass no faster than the host's clock while the processor sleeps (30 s of an
idle machine took 33 s; with it, 14 to 19 s).
