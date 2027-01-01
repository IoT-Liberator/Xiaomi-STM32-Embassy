# Buzzer and identify feedback

The [buzzer driver](../../../mcu/boards/purifier-boards/src/drivers/buzzer/mod.rs)
configures a PWM channel and sets the period and duty on all five OLED boards.
The [tone task](../../../mcu/apps/purifier/src/ui/buzzer.rs) owns the speaker on
each OLED board. The [scheduler](../../../mcu/crates/ui/src/panel/outputs.rs)
holds four requests and drops additional requests when full. A separate
`Silence` signal stops the active note and discards requests that preceded
it. A later update acknowledgement can still sound.
On 3H it times the fixed PWM gate. The other four speakers use a hardware
[sequence of notes](#elite-4-4-pro-and-smartmi).

## 3H behavior

- Each key down and the 5 s threshold of the two-key gesture request a 100 ms
  chirp if key sounds are enabled. See [panel input](../../apps/purifier/controls.md).
- A positive [identify request](../../protocols/service-91/README.md#4a-identify) requests one
  chirp even with key sounds disabled. The 500 ms on/off cycle is visual.
- Starting a chirp during a tone resets its end time. [Update hold](../../protocols/miio/README.md)
  requests silence and suppresses further chirps.

## Elite, 4, 4 Pro and Smartmi

The [sequencer](../../../mcu/boards/purifier-boards/src/drivers/buzzer/sequence.rs)
counts timer periods in the interrupt handler so that drawing the display
does not stretch a note. The duty cycle is 50%.

| Model | Output |
| --- | --- |
| Elite | A chime. TIM14 channel 1 on PA7 carries the pitch, a pulse of 6 ms on PA1 strikes it. The note begins as the pulse ends and dies away by itself |
| 4, Smartmi | TIM8 channel 3 on PC8 |
| 4 Pro | TIM8 channel 4 on PC9. PB14 goes high with the first tone and stays high |

[Panel feedback](../../../mcu/apps/purifier/src/power_and_tone.rs) selects
an event from the previous and current settings, key edges, contacts and
update state. Each [panel contract](../../../mcu/products/purifier/outputs.rs)
specifies which changes are audible and whether the lock can override
mute. The [sound set](../../../mcu/products/purifier/tone.rs) only turns an
accepted event into notes. The [waveform tests](../../../sim/cortexsim/tests/buzzer/chimes.rs)
exercise the resulting output at the timer. Pitch is in Hz and length in ms. The timer rounds each
period down to a whole microsecond. At 2445 Hz it uses 408 µs, about 2451 Hz
on the pin. The Elite acknowledgement keeps the PA1 strike and the
one-second decay interval.

| Cause | Elite | 4 | 4 Pro | Smartmi |
| --- | --- | --- | --- | --- |
| Key, identify | 2445 | 2445, 100 | 2445, 100 | 2445, 100 |
| Mode, level or brightness changed by the host | 2445 | 2445, 100 | 2445, 100 | silent |
| Switched on | 1832, 2179, 2907, 2747, 2179 | 3171, 100 | 1318, 1568, 2093, 1976, pause, 1568, 153 each | silent |
| Switched off | 2179, 2445, 2747 | 3171, 300 | 1568, 1760, 1976, 122 each | silent |
| Started on | as switched on | as switched on | as switched on | 2494, 100 |
| Started off | as switched off | as switched off | as switched off | 2494, 200 |
| Door or lid opened | 2747 three times | 3171, 300 | as switched off | 2494, 300 |
| Door or lid closed | 2445 | 3171, twice 100 | 1318, 1046, 122 each | 2494, twice 100, 50 apart |
| Child lock on or off | 2445 | 3171, three times 100 | 1976, three times 61 | silent |
| Controller update offered | 2445 | 3171, twice 100 | 1976, twice 61 | silent |

An update can cut a request short. In the [update scenario](../../../sim/cortexsim/tests/buzzer.rs)
with the fan running, Elite starts the PA1 strike. The
[file receiver](../../../mcu/boards/purifier-boards/src/boot/receive.rs)
silences the driver before the 6 ms pulse completes. No 2445 Hz waveform
appears in that run. On 4 and 4 Pro the update offer produces a tone.
Smartmi does not request one.

The buzzer preference mutes all of them. On 4 and 4 Pro the child lock's tone
sounds nevertheless. Starting a queued tone replaces the one that sounds. Faults silence it.
The identify chirp sounds on every OLED model whatever the preference.

## 3C and 4 Lite

The [polled runtime](../../../mcu/apps/purifier/src/runtime/segments/mod.rs) uses
TIM14 CH1 on PA7 for both 3C revisions and TIM3 CH4 on PB1 for 4 Lite.
Accepted keys request the [shared 2445 Hz tone](../../../mcu/products/purifier/tone.rs)
for 100 ms when sounds are enabled. A positive `91:21` identify request
also plays it when muted. Only the [dashes](../../protocols/service-91/README.md#4a-identify)
repeat. [Panel tests](../../../sim/cortexsim/tests/segmented/panel.rs) observe
simulated timer activity. Acoustic output remains unmeasured.

## Electrical output and limits

The 3H [fixed-tone output](../../../mcu/boards/purifier-boards/src/drivers/buzzer/fixed.rs) configures PC8 as AF3
push-pull and TIM8 channel 3 in PWM mode 1. The acknowledgement targets 2445 Hz
and the duty cycle is 50%. The timer runs at the APB2 timer clock with a
period of `floor(clock / 2445)` ticks. Compare preload is disabled. Writing
zero to CCR3 drives the pin low while the timer keeps running.

[OLED fault handlers](../../apps/purifier/fault-stop.md) stop the fan before silencing the buzzer. A
CPU stall without a handler can leave a tone active. The [fan deadline](../../apps/purifier/motor-deadlines.md)
does not gate TIM8 or TIM14. The [simulation suite](../../../sim/cortexsim/tests/buzzer.rs)
observes timer registers and pin waveforms. It cannot establish the output stage's current,
the sound level or whether the low level is electrically silent.
