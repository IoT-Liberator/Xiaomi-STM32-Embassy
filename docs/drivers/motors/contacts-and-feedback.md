# Contacts, fan output and speed feedback

All eight board profiles put [the same supervisor](../../apps/purifier/motor-supervision.md) between a
speed request and the motor timer. The OLED [fan driver](../../../mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs)
programs the PWM channel and its deadline gate. A stop disables the output
channel and the counter. A repeated command leaves an unchanged waveform running.
The [motor handle](../../../mcu/boards/purifier-boards/src/resources/motor.rs)
takes RPM on every OLED board and checks the contact levels and latched edges
in the same critical section as the final timer write.
The mapping from demand to timer registers is [board-specific](../../../mcu/products/purifier/motor.rs).

| Board | Timer output | Tachometer input | Open contacts | Supervision |
| --- | --- | --- | --- | --- |
| [3H](../../boards/purifier/ac-m6-b01.md) | TIM5 CH2 · PA1 | PA0 rising | PB4 | TIM4 gates TIM5, contact IRQ |
| [Elite](../../boards/purifier/meb1-board.md) | TIM3 CH2 · PB5, active low | PB4 falling | PA5 | TIM4 gate and contact IRQ |
| [4](../../boards/purifier/mb5-board.md) | TIM2 CH2 · PA1 | PA0 falling | PB4 door, PD2 grille | TIM4 gate and contact IRQ |
| [4 Pro](../../boards/purifier/ac-m15-sc-b01.md) | TIM4 CH3 · PB8 | PB9 falling | PC4 door, PA5 grille | TIM3 gates TIM4, contact IRQ |
| [Smartmi](../../boards/purifier/za1-board.md) | TIM2 CH2 · PA1 | PA0 falling | PB4 | TIM4 gate and contact IRQ |

On the five OLED profiles, the measured-speed scale uses 15 feedback pulses per revolution. A sample of 225
pulses in one second represents 900 RPM. The pulse rate used by the
synthetic 3H fan model is a separate test parameter. Counting edges
cannot distinguish useful rotation from noise, and software can miss
edges at high rates.

### Worked example with the 3H reference calibration

For a steady 75 µg/m³ reading, a linear curve and no additional demand,
the two bracketing anchors are 1,506 RPM at 55 and 1,721 RPM at 100.
Interpolation yields `1506 + round(215 × 20 / 45) = 1602 RPM`. After the
ramp settles, the [motor request](../../../mcu/apps/purifier/src/motor/outputs.rs)
is 1,602 RPM. TIM5 uses `floor(1602 / 4) = 400 Hz`. The [divider](../../../mcu/crates/purifier-core/src/fan.rs) uses 140,000 ticks
of the 56 MHz timer per period. The [3H route](../../../mcu/boards/purifier/ac_m6_b01.rs)
uses TIM5 CH2. The [gated timer](../../../mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs)
writes PSC 0, ARR 139,999 and CCR 70,000. Feedback has its own edge and
pulses-per-turn calibration.

## 3C and 4 Lite

[3C mb4](../../boards/purifier/mb4-board.md) and [3C mb4a](../../boards/purifier/mb4a-board.md) use TIM3 CH3
on PB0 with feedback on PA5 and a contact on PB12. [4 Lite](../../boards/purifier/rmb1-board.md)
uses TIM14 CH1 on PA4 with feedback on PA6 and a contact on PB4.
The [polling adapter](../../../mcu/apps/purifier/src/motor/polled.rs) counts rising
edges and samples the contact on every pass. A high level cancels power.
Without feedback the supervisor latches a stop at the first check at or beyond
[6,001 ms](../../../mcu/products/purifier/motor.rs) of drive, with zero retries.
A new local power press can clear the latch. A request received over UART cannot.

The [timer adapter](../../../mcu/apps/purifier/src/runtime/cooperative/registers.rs)
rounds the period to the nearest microsecond and buffers running changes
to period and duty together. A stop disables the timer and drives the pin
low. See the [fault stop](../../apps/purifier/fault-stop.md#3c-and-4-lite) for interrupted
polling. The [motor tests](../../../sim/cortexsim/tests/segmented/motor.rs)
exercise the timer and feedback. The [measurement comparison](../../../sim/comparison/README.md#fan-speed-feedback-on-3c-and-4-lite)
traces differences in MIoT `9:1` to counting windows and command periods.
These are simulated signals. A pulse between polls may escape detection.

## 3H

The [clock tree](../../../mcu/boards/purifier/ac_m6_b01.rs) provides
a 56 MHz timer clock. TIM5 receives the whole-Hz part of the nominal RPM divided by four.
The 390 RPM Sleep setting gives 97 Hz, with about 97 feedback pulses/s
observed on the reference unit. A request for 391 RPM keeps the counter
running at 97 Hz. A request for 392 RPM selects 98 Hz.
[Auto and Sleep](../../apps/purifier/auto-curve.md) describe the default continuous response and the optional tuning parameters.

The [contact interrupt](../../../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
stops TIM5 and latches the opening. The supervisor wakes on a TIM4 compare approximately
5 ms after each feed. A high sample opens the door immediately. Closed
samples must span 50 ms with no gap above 20 ms. Only the touch input
masks its own line until the task rearms it. The door input remains armed.
The [simulated door tests](../../../sim/cortexsim/tests/safety/fan_interlock.rs) also check the
poll path with the edge interrupt disabled. The 50 ms limit applies to
the simulation. Physical stopping time remains unmeasured.

The [door policy](../../../mcu/crates/purifier-runtime/src/motor.rs) separates
immediate motor inhibition from cancelling the power request. If an
opening interrupts a run and open samples span 250 ms, the controller
switches off, writes OFF to the EEPROM and waits for a new command.
An opening during stall backoff leaves the retry policy intact.
A brief pulse still stops the timer and can generate a door event. The
previous demand can resume only after the normal closure and rate checks.

The 250 ms interval is a design choice. In CortexSim, original version
0017 stayed on after a 100 ms opening and stayed off after 1,500 ms.
An opening of 300 ms switched it off in one run while 500 ms at another
point did not. These observations establish no fixed original threshold.
The [public scenarios](../../../sim/cortexsim/tests/safety/fan_interlock.rs)
check the sustained stop, command refusal and short pulse separately.
If the control task hangs before saving OFF, a [retained bit](../../../mcu/boards/purifier-boards/src/boot/retained_state/ram.rs)
prevents restart after the watchdog reset. This assumes preservation
of the reserved RAM and does not cover loss of power before writeback.

The firmware leaves PC2 untouched, which may be a brake line. The pin assignment
is inferred. Its electrical effect, the state of PA1 when the
timer is disabled or gated, and rotor coast-down still require measurements.
See [fault stops](../../apps/purifier/fault-stop.md) and [the TIM4 gate](../../apps/purifier/motor-deadlines.md).

## Elite, 4, 4 Pro and Smartmi

The [board IRQ handlers](../../../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs)
stop the fan timer on an opening edge and latch each contact separately.
The motor task consumes these latches and samples the actual levels. It
blocks running requests until the controller withdraws demand. A speed
published while the contact interrupts the control task cannot cancel
this block. The [message tests](../../../mcu/crates/purifier-runtime/tests/motor.rs)
exercise the interleaving and verify the closure and restart rules.
On the 4 and 4 Pro, either contact stops the motor and
[switches the unit off](../../apps/purifier/README.md). The
[MIIO reports](../../protocols/miio/properties.md) distinguish the lower filter door from
the top grille. The 4 Pro reads the shared EXTI group for PA5, PB7 and PB9
in a single snapshot. TIM3 gates the fan clock independently of the interrupt handler.

An opening also [cancels saved power](../../../mcu/boards/purifier-boards/src/boot/retained_state/backup_registers.rs)
in backup register 15. Either the interrupt or the motor task can record it.
After a reset, [settings restore](../../../mcu/apps/purifier/src/storage/settings.rs)
keeps the mode and speed but ignores a stale ON and schedules OFF for writeback.
Only a fresh drive accepted with the contacts closed clears the cancellation.
The [restart scenarios](../../../sim/cortexsim/tests/restart/contact_stop.rs)
cover a hung thread, reset before the next motor tick and an unavailable
EEPROM. This protection depends on retention of the backup domain. Loss of
that domain before OFF reaches the EEPROM is outside the guarantee.

The [controller](../../../mcu/apps/purifier/src/lib.rs) requests nominal RPM.
The [timer profiles](../../../mcu/products/purifier/motor.rs) select the conversion
at the driver boundary. Elite preserves fractional frequency. 3H and the
GD32 profiles use whole Hz.
The [register probe](../../../mcu/boards/purifier-boards/PORTS.md) tests channel
polarity, the complete command tables, contact stops, the Pro deadline and
the feedback counters. Real motor loads and electrical stop behavior are
outside these tests.
