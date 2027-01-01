# Buzzer and identify feedback

On all five OLED boards, the [buzzer driver](../../../mcu/boards/purifier-boards/src/drivers/buzzer/mod.rs)
owns the timer and its output pin. It resets the timer, selects active-high PWM
and sets zero duty before connecting the pin. The [indicator driver](../../../mcu/boards/purifier-boards/src/drivers/lights/mod.rs)
does this once per timer bank, keeping unused channels disabled.
The [startup tests](../../../sim/cortexsim/tests/startup/panel_pwm.rs) leave inverted
channels with nonzero compare values in the simulator, then check register
writes before each pin switches to the timer. These synthetic conditions
exercise handoff independently of the loader's actual register state.

The [control pass](../../../mcu/apps/purifier/src/runtime/control.rs)
owns the [speaker](../../../mcu/boards/purifier-boards/src/resources/control.rs).
It starts a sequence immediately. The timer interrupt advances notes
and pauses without blocking the control pass. A new cue replaces the
previous one. At firmware update entry the control pass stops the
speaker before it requests a motor stop. It suppresses new cues
throughout update hold. The independent motor interlock remains active.

## Choosing a cue

The [application](../../../mcu/apps/purifier/src/power_and_tone.rs) emits
at most one ordinary cue per control pass. Opening a contact comes first,
followed by closing it, changing power, changing the lock, and finally
acknowledging a key or a change to the mode, level or brightness. Only explicit key acknowledgements can sound before settings
are ready. The first settled pass plays the power-on or power-off cue.
The buzzer preference mutes all these cues, including lock changes.

A positive [identify request](../../protocols/service-91/README.md#4a-identify)
requests one key tone even when key sounds are disabled. The 500 ms on/off
cycle is visual. Update hold suppresses Identify feedback.

## Physical outputs

The 3H [fixed PWM gate](../../../mcu/boards/purifier/ac_m6_b01.rs)
uses a nominal 100 ms pulse at 2445 Hz for each cue. Starting a new cue replaces the
previous tone and restarts the pulse interval. The other four outputs support
[sequences of notes](../../../mcu/products/purifier/tone.rs).

The [sequencer](../../../mcu/boards/purifier-boards/src/drivers/buzzer/sequence.rs)
counts timer periods in the interrupt handler for all OLED speakers,
including the fixed gate. Display transfers and the choice of control
scheduler leave the note duration unchanged. The high interval is half
a period rounded down to whole timer ticks.

| Model | Output |
| --- | --- |
| Elite | A chime. TIM14 channel 1 on PA7 carries the pitch. A nominal 6 ms pulse on PA1 strikes it. The note begins as the pulse ends and dies away by itself |
| 4, Smartmi | TIM8 channel 3 on PC8 |
| 4 Pro | TIM8 channel 4 on PC9. PB14 goes high with the first tone and stays high |

The [waveform tests](../../../sim/cortexsim/tests/buzzer/chimes.rs) observe
the live timer and compare its output with independent pitch and duration
fixtures. Pitch is in Hz and length in ms. For the four outputs in the
table, the timer rounds each period down to a whole microsecond. At 2445 Hz
it uses 408 µs, about 2451 Hz on the pin.
The Elite acknowledgement keeps the PA1 strike and the one-second decay
interval. The first strike lasts six 1 ms periods. Later strikes use
`floor(previous_pitch_hz × 6 / 1000)` periods of the preceding pitch.

| Cause | Elite | 4 | 4 Pro | Smartmi |
| --- | --- | --- | --- | --- |
| Key, identify, mode, level or brightness | 2445 | 2445, 100 | 2445, 100 | 2445, 100 |
| Switched or started on | 1832, 2179, 2907, 2747, 2179 | 3171, 100 | 1318, 1568, 2093, 1976, pause, 1568, 153 each | 2494, 100 |
| Switched or started off | 2179, 2445, 2747 | 3171, 300 | 1568, 1760, 1976, 122 each | 2494, 200 |
| Door or lid opened | 2747 three times | 3171, 300 | as switched off | 2494, 300 |
| Door or lid closed | 2445 | 3171, twice 100 | 1318, 1046, 122 each | 2494, twice 100, 50 apart |
| Child lock on or off | 2445 | 3171, three times 100 | 1976, three times 61 | 2445, 100 |

[Update and fault tests](../../../sim/cortexsim/tests/buzzer.rs) start a tone
before injecting the event and check that output stops. The OLED behavior does
not require a model setting to enter update hold or honor mute.

## 3C and 4 Lite

The [polled runtime](../../../mcu/apps/purifier/src/runtime/cooperative/mod.rs) uses
TIM14 CH1 on PA7 for both 3C profiles and TIM3 CH4 on PB1 for 4 Lite.
The [board binding](../../../mcu/boards/purifier-boards/src/board/profile.rs)
selects the [2445 Hz, 100 ms pulse](../../../mcu/products/purifier/tone.rs)
from the installed gate's sound profile. It renders all accepted cues
with this pulse. A positive `91:21` Identify request plays it even when muted. Only the [dashes](../../protocols/service-91/README.md#4a-identify)
repeat. [Panel tests](../../../sim/cortexsim/tests/segmented/panel.rs) observe
simulated timer activity. Acoustic output remains unmeasured.

## Electrical output and limits

The 3H fixed-tone output configures PC8 as AF3
push-pull and TIM8 channel 3 in PWM mode 1. The acknowledgement targets 2445 Hz
and the duty cycle is 50%. The timer runs at the APB2 timer clock with a
period of `floor(clock / 2445)` ticks. Compare preload is disabled. Writing
zero to CCR3 drives the pin low. The sequencer then stops the counter.

[OLED fault handlers](../../apps/purifier/fault-stop.md) stop the fan before silencing the buzzer. A
CPU stall without a handler can leave a tone active. The [fan deadline](../../apps/purifier/motor-deadlines.md)
does not gate TIM8 or TIM14. The [simulation suite](../../../sim/cortexsim/tests/buzzer.rs)
observes timer registers and pin waveforms. It cannot establish the output stage's current,
the sound level or whether the low level is electrically silent.
