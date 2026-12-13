# Buzzer

The [PC8 and TIM8 pin map rows](PINMAP_AC-M6-B01.md#3-pin-table-lqfp64-pin-name-order)
confirm PC8, TIM8 channel 3, PWM mode 1 and 50% duty [C]. The 2 kHz tone,
60 ms chirp and 500 ms on/500 ms off identify cycle are placeholders pending
bench work (WP-0.4). The driver runs with the rest of the firmware on the 3H's STM32 (2026-12-11).

Compare preload is disabled: writing zero to CCR3 drives the output low. Fault
handlers stop the fan first and then silence the buzzer. Update preparation
silences it and suppresses button chirps until the hold ends. Identify is an
explicit request and sounds even when the buzzer setting is off. Each qualified
button press chirps when the setting is on, even though it has no local action.
These two behavior choices remain owner questions.

Bench questions: what tone frequency is appropriate; is the element driven
directly or through a transistor; and what loudness results at 50% duty?

Entering update hold clears any pending Identify and latches silence; a session change discards a pending Identify but does not stop an already running pattern.

## Known limits

- "Silent" is compare value 0 with the timer running and the output enabled, so the pin is driven low rather than
  left floating. That the low level is the quiet, currentless state of the output stage is assumed, not measured.
- A fault handler silences the buzzer with one register write after the fan stop. A stall in which no handler runs
  (for example a loop with every interrupt masked) leaves a tone that was sounding at that moment on until the power
  is cycled: the supervisor deadline gates the fan clock in hardware (SUPERVISOR_DEADLINE.md), nothing comparable
  gates TIM8.
- The simulation checks the timer registers only; the pinned Renode release does not store the main-output-enable
  register of TIM8 (SIMULATION.md), so that part of the set-up is covered by reading the code, not by a test.
- A chirp requested while the request queue of four is full is dropped. A press while the link is preparing an update
  does not chirp.
