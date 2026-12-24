# Contacts, fan output and speed feedback

All five applications put the [supervisor](SUPERVISOR.md) between a speed
request and the motor timer. A stop disables the output channel and the
counter. A repeated command leaves an unchanged waveform running.
The mapping from demand to timer registers is [board-specific](../mcu/crates/profiles/src/motor.rs).

| Board | Timer output | Tachometer input | Open contacts | Supervision |
| --- | --- | --- | --- | --- |
| [3H](PINMAP_AC-M6-B01.md) | TIM5 CH2 · PA1 | PA0 rising | PB4 | TIM4 gates TIM5, supervisor on interrupt executor |
| [Elite](PINMAP_MEB1.md) | TIM3 CH2 · PB5, active low | PB4 falling | PA5 | Contact IRQ and application loop |
| [4](PINMAP_MB5.md) | TIM2 CH2 · PA1 | PA0 falling | PB4 door, PD2 grille | Contact IRQ and application loop |
| [4 Pro](PINMAP_VB4.md) | TIM4 CH3 · PB8 | PB9 falling | PC4 door, PA5 grille | Contact IRQ, application loop and TIM3 timeout IRQ |
| [Smartmi](PINMAP_ZA1.md) | TIM2 CH2 · PA1 | PA0 falling | PB4 | Contact IRQ and application loop |

The speed scale uses 15 feedback pulses per revolution. A sample of 225
pulses in one second represents 900 RPM. The pulse rate used by the
synthetic 3H fan model is a separate test parameter. Counting edges
cannot distinguish useful rotation from noise, and software can miss
edges at high rates.

## 3H

The [board](../mcu/boards/board-3h/src/lib.rs) uses a 56 MHz timer
clock. The application preserves the v17 integer frequency table.
For example, the nominal 390 RPM Sleep setting gives 97 Hz. The
observed feedback rate at this setting is about 97 pulses/s.
[Auto and Sleep](AUTO_CURVE.md) describe the optional continuous curve.

The supervisor wakes on door edges and a TIM4 compare approximately
5 ms after each feed. A high sample opens the door immediately. Closed
samples must span 50 ms with no gap above 20 ms. An opening that fits
inside an interrupt re-arm gap can go unseen. The [simulated door tests](../sim/cortexsim/tests/safety.rs)
also check the poll path with the edge interrupt disabled. Their 50 ms
limit is a simulation criterion, not a physical stopping time.

The clock-only build leaves PC2 untouched. With `fan-brake`, software
stops the clock before asserting the brake and releases the brake
before starting the clock. Simulation uses active low. The hardware
variant inhibits running while polarity is unknown. The pin assignment
is inferred. The electrical effect of PC2, the state of PA1 when the
timer is disabled or gated, and rotor coast-down still require measurements.
See [fault stops](FAULT_STOP.md) and [the TIM4 gate](SUPERVISOR_DEADLINE.md).

## Elite, 4, 4 Pro and Smartmi

The [board IRQ handlers](../mcu/boards/purifier-ports/src/board/interrupts.rs)
stop the fan timer on an opening edge and latch each contact separately.
The software consumes the latch and samples the actual levels in the next
control pass. On the 4 and 4 Pro, either contact stops the motor and
[switches the unit off](PURIFIER_PROFILES.md). The
[MIIO reports](MIIO_PARITY.md) distinguish the lower filter door from
the top grille. The 4 Pro reads the shared EXTI group for PA5, PB7 and PB9
in a single snapshot. Its TIM3 interrupt has different behavior from the
3H timer gate.

The [emulator controller](../mcu/apps/app-purifier/src/lib.rs) requests
nominal RPM directly. The timer codec keeps fractional frequency information.
The [register probe](../mcu/boards/purifier-ports/PORTS.md) tests channel
polarity, the complete command tables, contact stops, the Pro deadline and
the feedback counters. Real motor loads and electrical stop behavior are
outside these tests.
