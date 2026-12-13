# Door and fan drivers

The AC-M6-B01 v17 pin map identifies PA1 as TIM5 CH2 fan clock, PA0 as rising-edge tach input, and PB4 as door input (high means open), all tagged [C]. See [PINMAP §3 and §5](PINMAP_AC-M6-B01.md). These are static-analysis observations, not electrical measurements. PC2’s role and the board-level stop/BRK action remain open. Stop disables TIM5 CH2 and its counter.

TIM2 provides Embassy time. TIM5 runs at the 56 MHz APB1 timer clock and produces a nominal 50% duty waveform. A repeated drive does not restart it. The door filter reports an open sample immediately. Closed qualification is sampled: closed samples must span 50 ms with no gap above 20 ms; the first sample cannot qualify. An opening shorter than the sampling period can be missed.

```text
EXTI PA0 rising -> high-priority tach task -> atomic counter
EXTI PB4 edge / 5 ms ticker -> high-priority supervisor task
  -> door filter + tach count -> supervisor -> TIM5 CH2 PA1
thread executor -> heartbeat
```

The supervisor samples every EXTI edge that arrives while its wait is armed and every 5 ms regardless. An open pulse that starts and ends in one re-arm gap (less than 5 ms) may go unseen. S1 concerns the open state and is bounded by the poll. In the orchestrator's container run (Renode 1.16.1) the watchpoint-based EXTI-path reaction was 102 µs, with a 55.035 ms first clock start. The poll path should react within one 5 ms period plus scheduling and model resolution (approximately 6 ms); its test requires at most 50 ms virtual time. Actual interrupt latency and physical stop response need hardware measurement.

At a simulated 1000 Hz, the same run read TIM5 CR1 as `0x81` running and `0x80` stopped, CCER CC2E as `0x10` running and zero stopped, ARR as `0x3E7F`, and CCR2 as `0x1F40`. The model checks both CEN and CC2E. Renode requires a direct GPIO-to-EXTI connection; see [SIMULATION.md](SIMULATION.md).

Simulation-only placeholders, **not measured**: 1000 Hz demand; minimum 200 Hz, maximum 3200 Hz (v17 range check, PINMAP §5), stall threshold 200 Hz, spin-up 1000 ms, stall window 1000 ms, backoff 2000 ms, two retries, healthy reset 10000 ms, change interval 500 ms, door close qualification 50 ms, and maximum sample gap 20 ms. Simulated spin-up is 100 ms and FG/clock ratio 1/10. Hardware builds carry the stock-derived motor parameters instead (see "Motor parameters on hardware").

Open items:

- An always-armed open latch or hardware interlock is an open design question for the owner and bench; polling cannot catch every short pulse.
- The motor parameters are stock-derived and the FG ratio comes from the bench ("Motor parameters on hardware", `board_3h::TACH_PULSES_PER_REV`); debounce and physical stop behavior are not measured. PC2/BRK remains unverified.
- PA1's electrical level when CC2E is zero is not established.
- EXTI per-edge tach counting may drop pulses at high FG rates. After measuring the FG rate, a hardware counter is a candidate: PA0 also supports TIM2_ETR and TIM5_CH1.
- Panic, HardFault, NMI and unhandled interrupts stop TIM5 and halt; see [FAULT_STOP.md](FAULT_STOP.md). Hangs and lockup close the fan clock gate; see [SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md).
- The supervisor's positive pulse check does not prove adequate speed or reject noise.

From `mcu/`, run `cargo xtask sim` for smoke, normal safety, and the separate unknown-parameters S7 variant; run `cargo xtask sim-mutants` to verify the door-ignored, stall-ignored, and tach-dropped mutants are rejected by their named safety assertions. See [Renode README](../../sim/renode/README.md).

The supervisor's periodic sample uses the one-pulse TIM4 compare interrupt 5 ms after each feed,
independent of the shared Embassy alarm queue; its executor runs on SPI4 at P6. Door edges still wake it directly.

## Stop variants (WP-2.4c)

The default clock-only variant never configures or drives PC2. The `fan-brake` variant stops the clock before asserting the brake, and releases the brake before starting the clock. `emergency_stop` also stops the clock before asserting the brake. If the brake level is unknown, S7 prevents running and PC2 is not configured.

Physical stop and brake semantics remain unproven until hardware-in-the-loop measurement: PA1 level with the
channel disabled or timer gated, PC2 role and polarity, and motor response are unknown. The Renode oracle observes
timer registers and the PC2 line, not the motor. S1 is therefore not claimed on hardware. S7 stops the motor in a
build without parameters, which only the `sim-params-unknown` variant is.

Simulation uses PC2 low for asserted and high for released as a placeholder; PC2 is a candidate BRK [V] in the PINMAP PC2 row, not an electrical measurement. The bench must establish PC2’s role, its active level, whether clock-only must drive PC2 high as v17 does once its motor clock is initialized, and the required release-to-clock delay.

The bench must also establish the electrical state of PC2 before firmware configures it, including during the stock bootloader, and whether immediate brake assertion after removing the clock is acceptable at full speed or requires a delay or ramp. A fault before board initialization cannot assert the brake because PC2 is not yet an output; our firmware has not started TIM5 at that point, but what the pins do electrically before that (reset state, stock bootloader) is not established and belongs to the same bench session. The ordering is a software policy verified in simulation only and is not evidence that PC2 is a brake.

### Review record (WP-2.4c)

Safety tier: reviewed by the orchestrator and, independently, in two passes by the Codex reviewer (static review; it cannot
build for the target or run Renode).

- First pass (partial: no builds or simulation on its side). Applied: the brake mutant can only be built for the simulation
  brake build (compile error otherwise); host tests compare exact call logs for every transition and policy; the fault test
  requires the brake to be released before the fault is injected; the boot test reads GPIOC MODER to tell a driven low from
  the reset level, and the clock-only test checks that PC2 stays an input; bench questions extended.
- Second pass (partial: could not read the vendored HAL sources or run the mutants). It confirmed the first-pass findings as
  closed, ran the host tests (8/8 with and without `fan-brake`), and asked for one doc qualification, applied. The open HAL
  question was closed by the orchestrator: `Output::set_level` writes BSRR, as the emergency path does, so there is no
  read-modify-write a fault could interrupt.
- Orchestrator checks: PAC accessors (`set_bs` bit n, `set_br` bit 16+n); embedded clippy for the four feature
  combinations; `xtask faults` on the default and the brake ELF; Renode: door open → clock stopped after 101 µs and brake
  asserted 4 µs later (virtual time, 5 ms poll not on the path because the edge interrupt fires).

Not covered: brake polarity unknown in a simulated build (host test only: `ClockAndBrake(None)` never starts and never
drives the line); a release-to-clock or stop-to-brake delay (none implemented, bench decides); PC2 in the clock-only build
is left as an input, whereas v17 drives it high once its motor clock is initialised — the fan driver may need that level to
run at all (bench).

## Motor parameters on hardware

Every hardware build carries the motor parameters derived from stock behaviour (owner,
2026-12-04): minimum and stall threshold at the stock Sleep speed (97 Hz fan clock, 390 rpm),
maximum 550 Hz (2200 rpm), 5 s spin-up grace, 2 s stall window, 10 s backoff, two retries, 30 s
healthy reset, 500 ms change interval. Until 2026-12-09 they came only
with a `bench-motor` build feature, and an image built without it never ran the motor
(`PARAMS_UNKNOWN`); the feature is gone so no hardware image can be built that way again. The
`sim-params-unknown` variant still checks that missing parameters stop the motor.
