# Smartmi exploratory comparisons

The first replay used 81 sessions on six application revisions. It matched
261 of 261 announcements and 1,184 of 1,296 requested replies. The 112 rows
below include 110 different replies and two incomplete exchanges. The IDs
refer to the original ordering and remain stable across reruns. This is a
record of observations, independent of the [shared assertions](scenarios.rs).
A follow-up with changed input, a later observation or an extra request
cannot replace the original row.

| Rows | Count | Observation and disposition |
| --- | ---: | --- |
| 001–002, 004, 015 | 4 | CA4 mixed reads depend on initial settings. Explicitly setting four preferences before the replay resolved these reads. The power-up state of the physical panel is unknown. |
| 003, 005–006 | 3 | CA4 returned ambiguous errors for unknown addresses. The candidate [keeps each address](../scenarios/ca4.rs), preserves the order of valid neighbours and reports a status per property. |
| 007–013, 017, 019, 021, 023, 028 | 12 | [CA4 0017](../../../mcu/apps/humidifier/README.md) starts 2:10 at zero and 2:11 at 200. The latter accounts for these twelve corrections. Neither field is used as motor feedback. |
| 029 | 1 | A valid climate transfer and an explicit stationary speed sample matched. Removing the speed sample broke the match. |
| 014, 016, 018, 020, 022, 024–027 | 9 | CA4 level changes were refused with a measured empty tank. A nonzero sample yielded different results. Tests separate empty, missing and valid measurements and preserve other writes in the same batch. |
| 030–033, 045 | 5 | The cold fallback assumed erased storage even when the fan had no EEPROM peer. [Corrected](../../../mcu/apps/fan/README.md) on all five fan images. Repeated before power-on, while running and after power-off. |
| 034–035, 040, 043, 046–047, 052, 055 | 8 | ZA5 returned climate values before its first conversion. Two reads also included missing-storage settings. The candidate withholds missing readings and rejects damaged CRCs. The shared script now waits for an actual transfer. |
| 036–038, 041–042, 048–050, 053–054 | 10 | Six ZA5 batch writes and four subsequent reads diverged. Separate requests reached OFF on both implementations. Combining ON and OFF left the reference on. The candidate [executes the complete batch](../scenarios/fan.rs), including the trailing OFF. |
| 039, 051 | 2 | After idle the reference could decrement before the first read and stop early. The candidate keeps the full interval from SET, including after replacement and across clock wrap. |
| 044 | 1 | ZA5 0018 lock readback changed when varying one input or delaying the first request. The restore notification occurred later. Pin function, polarity and startup ordering remain unconfirmed. |
| 056 | 1 | The CA4 restart matched with a retained simulated memory peer. The candidate uses an independent journal. The physical storage layout remains unknown. |
| 057–086, 088–105 | 48 | Legacy fans stopped in a no-feedback setup. Regular synthetic edges on the reference PA3 input removed 24 rejected speed changes and 24 differing reads. A diagnosis injected into the candidate separately demonstrated the stopped path. The [ARM scenario](../scenarios/fan.rs) asserts the stop, timer cancellation and repeated refusals. It does not infer a trip threshold from the replay. |
| 087 | 1 | A new identity interrupted a ZA4 0014 GET. Repeating the GET after announcement matched. The first request remains unanswered. |
| 106 | 1 | The ZA5 0024 reply arrived about 15 ms beyond the old capture limit. Extending the same exchange preserved its prefix and yielded a match. |
| 107–112 | 6 | A transition on two simulated ZA5 inputs at 300 ms started the reference before the first SET. This changed swing acceptance and two reads on each revision. Stable inputs from reset and a read after conversion gave 34/34 in a separate control. Actual wiring and idle levels remain unknown. |

## Replaying the 98 differences

The original 112 rows include five storage controls and nine empty-tank
controls. The subsequent 98 consist of 96 differing replies and two
incomplete exchanges. Keep the denominator and inputs fixed when comparing
the two candidate builds.

| Inputs | Earlier matches | Current matches | Newly matching rows |
| --- | ---: | ---: | --- |
| Historical | 1,184 | 1,192 | 007–013, 023 |
| Same missing memory in five sessions | 1,189 | 1,197 | 007–013, 023 |
| Same memory plus zero water in two sessions | 1,198 | 1,210 | 007–013, 017, 019, 021, 023, 028 |

Each row covers 1,296 requested replies and preserves all previous matches
on the same inputs. The last row still has 84 differences and two incomplete
exchanges. The following controlled comparisons use different inputs or
capture windows. Their results cannot be added to the historical score.

| Family | Rows investigated | Matched under controlled inputs | Still different under those inputs |
| --- | ---: | ---: | --- |
| CA4 | 21 | 14 | Four initial settings and three unknown-address replies |
| ZA3 and ZA4 | 49 | 49 | None. The original interruption at 087 remains recorded |
| ZA5 | 28 | 16 | Ten batch effects and two countdowns |

On CA4, valid sensor and storage peers, explicit zero water, stationary
speed and no reported fault yielded 63 of 70 matches. The 0017 startup
values require no injected auxiliary words. Setting the same preferences
before the queries resolved the remaining four settings differences.
The candidate continues to return one addressed status per property.
Fourteen isolated unknown-address trials produced twelve malformed
reference groups, one address or count mismatch and one correctly
addressed response. No reference failure is waived.

A separate powered-time test changed from 16 to 58 matches out of 58.
The counter at 2:9 follows elapsed whole clock boundaries while power is
requested. An explicit OFF saves the total. An injected trip must leave a
pending checkpoint intact during a storage outage. These checks cover
the application clock and journal, independently of physical motor time.

## Sustained fan controls

On the three legacy images, 87 of 136 sustained replies initially matched.
A single rising edge left that result unchanged. Alternating PA3 every
10 ms from 2.2 s removed all 48 speed discrepancies. Two ZA4 queries were
interrupted by announcements, leaving 134 matches. A separate controlled
run with the lock set first, the same edge train and three short PA4
pulses matched 136 of 136 without interruption. These counts used the
experimental zero-read bus model. The same lock and pulse controls
without PA3 transitions gave 118 matches and three stall warnings.
These are diagnostic stimuli, with no implication about how to drive a device.

Extending the sweep to 65 commands exposed a spontaneous restore on
both ZA4 revisions after 56 replies. Keeping the same PA4 cadence through
the fourth pulse at 16 s yielded 195 of 195 matches across the three
revisions. Without PA4 the restore returned. Without PA3 the stall returned.
The adapter still rejects an unexpected line.

Two repeated-GET trials on ZA3 gated USART1 72 cycles into a 4,170-cycle
frame. The previous simulator completed the byte with the clock stopped.
CortexSim now delivers it 4,098 cycles after the clock resumes. Both
trials kept all 73 reply hashes. A completed host byte cannot establish
whether a physical receiver can decode a stretched bit.

## ZA5 timing and batches

Across 16 sessions, a completed climate transfer, defined panel inputs
and a complete observation window brought 224 matches to 240 out of 252
under two request schedules. The same 12 replies still differed. In six
separate trials the reference stayed on after a batch ending in OFF.
Individual requests in order reached OFF on both peers. The candidate
returns a status for each representable operation and honors the final OFF.

On both revisions, the first observed OFF after requesting one second
from idle was at 278 ms on the reference and 1,039 ms on the candidate.
These are observation times, not exact switching instants. A replacement
timer on the reference could retain the previous phase. The candidate
starts a fresh interval and supports cancellation. No fixed subtraction
can describe both cases.

On both ZA5 revisions, a fixed high or low input behaved like the undriven
control. Continuous edges suppressed the stall report through 25 simulated
seconds. Removing the signal delayed the warning and the later OFF report.
The alternative uses an explicit synthetic fault to cancel demand immediately.
It does not copy the delay between the reference warning and OFF.

## Other findings

CA4 converts the same validated sensor word independently into Celsius and
Fahrenheit. Quantizing Celsius first can change the Fahrenheit result.
The [GPIO tests](../scenarios/ca4_bus.rs) exercise positive and negative
temperatures and recovery after a failed transfer. On 36 controlled samples
the numerical values agreed. Two reference strings displayed negative zero.
The candidate formats integral zero tenths as 0.0. The comparison remains
byte-exact.

The F030x8 model reports five reserved timer words in the fan applications.
The exploratory sensitivity runs compared 75 fan sessions with each of three
bus responses. UART data and EEPROM write sequences agreed across modes.
The observed timestamps differed by up to 170 µs. Nonzero reads also changed
the attempted writes. A strict diagnostic therefore still limits what can be
concluded about the reference. These observations grant no OEM exceptions.

## What still needs physical measurements

Confirm the actual microcontroller, loader handoff, pin functions and pull
levels on each revision. Exercise both CA4 buses, the secondary serial link,
water sensing, panel and motor feedback. Measure fan tach signals, oscillation,
display and battery behaviour, power interruption and fault recovery. Neither
the synthetic store nor the injected trip specifies physical programming
time, feedback thresholds or actuator safety.
