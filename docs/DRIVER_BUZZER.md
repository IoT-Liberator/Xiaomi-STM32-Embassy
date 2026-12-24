# Buzzer and identify feedback

All five profiles carry a buzzer preference. [app-3h](../mcu/apps/app-3h/src/beep.rs)
connects the [shared scheduler](../mcu/crates/panel-service/src/outputs.rs) to its
output, and the 4 Pro plays [notes](#4-pro). Elite, 4 and Smartmi implement only
the [identify blink](UI_OLED.md) in simulation.

## 3H behavior

- Each key down and the 5 s threshold of the two-key gesture request a 60 ms
  chirp if key sounds are enabled. See [panel input](PANEL_INPUT.md).
- A positive [identify request](MIIO_EXTENSIONS.md#4a-identify) requests one
  chirp even with key sounds disabled. The 500 ms on/off cycle is visual.
  The application uses `Beeper::chirp` for this request. The separate repeating
  `Beeper::identify` pattern is available in [purifier-core](../mcu/crates/purifier-core/src/beep.rs).
- The queue holds four chirp requests and drops additional requests when full.
  A new chirp during a tone resets its end time. `Silence` has a separate signal
  and clears the active tone and queued chirps. [Update hold](LINK_SERVICE.md)
  requests silence and suppresses further chirps.

## 4 Pro

The [driver](../mcu/boards/purifier-ports/src/board/buzzer.rs) uses TIM8 channel 4
on PC9 at 50% duty. The timer's interrupt counts the periods of each note, so
that drawing the display does not stretch it. PB14 goes high with the first
tone and stays high.

| Cause | [Notes](../mcu/crates/profiles/src/tone.rs) in Hz |
| --- | --- |
| Changed mode, level or brightness, identify | 1760 for 122 ms |
| Door or lid closed | 1318, 1046 for 122 ms each |
| Switched off, started switched off, opened while off | 1568, 1760, 1976 for 122 ms each |
| Switched on | 1318, 1568, 2093, 1976, pause, 1568 for 153 ms each |
| Child lock on or off | 1976 three times for 61 ms, 61 ms apart |
| Controller update offered | 1976 twice for 61 ms, 61 ms apart |

The buzzer preference mutes all of them except the child lock's. A new tone
replaces the one that sounds. Faults silence it.

## Electrical output and limits

The [3H driver](../mcu/boards/board-3h/src/buzzer.rs) configures PC8 as AF3
push-pull and TIM8 channel 3 in PWM mode 1. The target frequency is 3100 Hz
and the duty cycle is 50%. The timer runs at the APB2 timer clock with a
period of `floor(clock / 3100)` ticks. Compare preload is disabled. Writing
zero to CCR3 drives the pin low while the timer keeps running.

[Fault handlers](FAULT_STOP.md) stop the fan before silencing the buzzer. A
CPU stall without a handler can leave a tone active. The [fan deadline](SUPERVISOR_DEADLINE.md)
does not gate TIM8. The [simulation suite](../sim/cortexsim/tests/buzzer.rs)
observes timer registers. It cannot establish the output stage's current,
the sound level or whether the low level is electrically silent.
