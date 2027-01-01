# Segment display controllers in CortexSim

Both 3C revisions and 4 Lite use the same [control cycle](../../../../mcu/crates/purifier-runtime/src/cycle.rs)
and [motor supervisor](../../../../mcu/crates/purifier-core/src/motor.rs) as the
OLED profiles. The [polling adapter](../../../../mcu/apps/purifier/src/polling/mod.rs)
supplies timestamped samples. Each profile binds its own speed table and
peripherals. The [runtime](../../../../mcu/apps/purifier/src/runtime/cooperative/mod.rs)
uses the board's fan timer and a separate timer for the shared key chirp.
The [3C](../../../../mcu/boards/purifier/three_c.rs) and [4 Lite](../../../../mcu/boards/purifier/rmb1_board.rs) board declarations select the wires.
The [entry](../../../../mcu/apps/purifier/src/runtime/cooperative/boot.rs) starts
from the packed program, remaps 48 vectors into SRAM and arms a 20 ms SysTick
deadline and a nominal 200 ms independent watchdog. CortexSim supplies a
synthetic loader area. [Protection scenarios](../../tests/segmented/protection.rs)
inject an undefined instruction, a blocked loop and a blocked loop with
interrupts masked. The masked case relies on the watchdog.

Both directions of the particle UART use the same [Cubic session](../../../../docs/drivers/sensors/particles.md)
as the OLED boards. The dispatcher sends at most one command byte per pass.
The display shifts one byte per pass. [Circular DMA](../../../../mcu/boards/stm32f0-wiring/peripherals/uart/dma.rs)
preserves radio input during Auto calculations. A receive error invalidates
the current line through its delimiter. The [UART scenarios](../../tests/segmented/air.rs)
include concurrent reads and two full turns of the buffer. MIoT formatting borrows the parsed property batch
to avoid another copy in the 8 KiB SRAM. The [4 KiB diagnostic ring](../../../../docs/protocols/service-91/particle-diagnostics.md)
would exceed available stack headroom. It is absent from these images.
The [stack probe](../../tests/harness/particle_uart.rs) counts consecutive
untouched words at the bottom of the painted region. An allocation can
leave words unwritten or write the same pattern. The observed depth is
an estimate for one image and workload.

Run from the repository root with the pinned Rust toolchain.

```sh
(cd mcu && rustup target add thumbv6m-none-eabi)
(cd mcu && cargo test --locked -p purifier-boards --test routes)
(cd mcu && cargo test --locked -p purifier --test segmented --test segmented_air)
sim/cortexsim/firmware/segmented/test.sh
```

[Host tests](../../../../mcu/apps/purifier/tests/segmented.rs) exercise adjacent
Auto anchors in both directions, Favorite limits, the two 3C key layouts,
4 Lite display wake, locked controls and rejected firmware update requests.
The [radio scenarios](../../tests/segmented/radio.rs) check both cloud and offline traffic, region replies, filter
counter units, freewheeling RPM, countdown steps and the order of the contact
event relative to the power report. A simulated cloud status is a UART
input. These tests make no connection to a remote service.
The [ARM scenarios](../../tests/segmented.rs) boot each packed program through its vector table,
reject all three update requests on the radio UART, resume normal polling
and receive H42, H43 and H44 samples on the other UART. With the radio silent,
the timer must follow the H44 floor and drop it after each sensor change. The tests compare the entire
flash before and after each refusal, check for unwanted fan starts and
EEPROM writes, and require an empty strict-access log. A stream of corrupt
frames must leave the last sample intact, then let it expire. Good frames
restore the reading and the Auto command. Only 4 Lite uses the climate
sensor. Its [climate scenarios](../../tests/segmented/climate.rs) check that
a failed transfer withdraws both readings, including cached source details,
and a good frame restores them. A Fahrenheit value above 99 blanks the two
temperature digits. The radio continues to report Celsius.
The [private comparison](../../../comparison/README.md) runs an independent set
of common observations on each original and candidate.

## Local controls

The [key layout](../../../../mcu/products/purifier/segment_keys.rs) assigns
actions and thresholds to the two inputs. The [key handler](../../../../mcu/apps/purifier/src/segment_keys.rs) accepts
short presses on release after at least 30 ms and less than 2 s. The
[panel tests](../../tests/segmented/panel.rs) check the digit frames, mode
indicators, chirp and motor command. The [product map](../../../../mcu/products/purifier/segments.rs)
selects digits, symbols and intensity. The [renderer](../../../../mcu/apps/purifier/src/segment_display.rs)
fills 14 bytes of display RAM. The [GPIO driver](../../../../mcu/apps/purifier/src/runtime/cooperative/display.rs)
serializes the frame on the declared two- or three-wire bus.

| Board | Short presses | Holds |
| --- | --- | --- |
| 3C mb4 | The combined key starts the unit or cycles mode while running. The other key cycles brightness. | Release the combined key after at least 2 s to turn off. There is no local lock toggle. |
| 3C mb4a | Power toggles operation. Mode cycles while running. | Release Mode after at least 5 s to toggle the lock. |
| 4 Lite rmb1 | Power toggles operation. While running at brightness zero, the first Mode tap wakes the display without changing stored brightness. The next cycles mode. | Hold Mode alone for 7 s to unlock. The lock clears **while held**. Only the radio can enable it. |

On 4 Lite the unlock press cannot change mode, start the fan or clear a
motor latch. Opening the contact or overlapping Power and Mode while
locked cancels the gesture. [Host tests](../../../../mcu/apps/purifier/tests/segmented/controls.rs)
exercise cancellation and the threshold. CortexSim checks the lock after a
6.9 s press, during a 7.1 s hold and after release.

An opening or a stall cancels a held Power key. Releasing it must
leave the fan stopped. A new press after closure or feedback recovery
must work. On 4 Lite both stops end the temporary display wake. A [motor latch](../../../../docs/apps/purifier/motor-supervision.md) inhibits radio restart
after a watchdog reset or a stall across warm reset. These are candidate
safety policies tested in simulation.

## Stack use during a radio request

The [linker map](../../../../mcu/apps/purifier/segments.x) allows 8 KiB SRAM.
The 192-byte vector table, 32-byte radio receiver and four-byte motor latch
leave 7,964 bytes for the stack. The minute of particle history stays in
[Polling](../../../../mcu/apps/purifier/src/polling/mod.rs). An atomic MIoT
write stages the [numeric appliance state](../../../../mcu/apps/purifier/src/numeric.rs)
with the history held separately. The [motor pass](../../../../mcu/apps/purifier/src/motor/polled.rs)
returns before [the UART adapter](../../../../mcu/apps/purifier/src/runtime/cooperative/radio.rs)
needs the line buffer.
[write_result](../../../../mcu/crates/miot-session/src/numeric.rs) stages the
write and formats every status into the caller's line before committing.
These functions stay out of line to limit overlapping stack allocations.
The [session](../../../../mcu/crates/miot-session/src/session.rs) borrows
the decoded batch and reuses the consumed input line for the pending reply.
The UART adapter borrows the outgoing frame in place. Moving the frame
can reserve a second 520-byte slot and overwrite the retained motor latch.
A busy transmitter retries the same byte. The DMA ring keeps receiving
until the reply is complete. A detected overrun discards the damaged line.

The [combined load test](../../tests/segmented/air.rs) registers three
external sources with full-length names and all six channels, changes a
curve, queries a SET domain, opens the contact during a 32-item write and checks the vector table
and retained latch. A separate case rejects a fourth registration without
evicting a source. Recheck the painted stack on each compiled image after
changing the buffer layout or the source capacity.

From `mcu/`, run `cargo xtask sim --board rmb1 capacity_under_load -- --nocapture`
and record `deepest_write_bytes` and `untouched_bytes` with the printed
image digest. Repeat with `mb4` and `mb4a` for the two 3C revisions.

## Radio behaviour

The [telemetry policy](../../../../mcu/apps/purifier/src/miio/numeric/telemetry.rs)
selects the [session schedule](../../../../mcu/crates/miot-session/src/session/queries.rs).
The 3C revisions request a MAC, and only the later revision requests a
country code. They send changes offline and repeat their initial cloud
snapshot. With the fan running, opening the contact reports power off
before event 9:3. Both revisions use 20 for PM in warmup notifications.
Control and direct reads still depend on validated sensor samples.

4 Lite polls before announcing its identity and requests the country
without the MAC. Offline it still answers commands and checks the network,
but suppresses changes and events. When connected, it sends a single
snapshot with climate, reports the filter separately after power-on and
sends the contact event before the power-off report. On all profiles the
interlock stops the drive independently of UART ordering or acknowledgement.

The RPM readout uses measured feedback, including coast-down. The
[original and candidate measurement windows](../../../comparison/README.md#fan-speed-feedback-on-3c-and-4-lite)
explain why the same rounded fan command can yield different RPM readings.
The [filter scenarios](../../tests/segmented/storage.rs) start with known
records as well as blank storage. They check rounding at the boundary of
a percentage point on 3C and a day on 4 Lite.
Countdown expiry does not operate the motor. The 4 Lite rejects
values outside the unsigned 16-bit range instead of wrapping them. No
profile enables automatic MCU updates.

### Service 91

The [numeric link](../../../../mcu/apps/purifier/src/miio/numeric/mod.rs) implements
the [segment subset](../../../../docs/protocols/service-91/README.md#segment-panel-profiles).
The [shared property map](../../../../mcu/crates/miio-device/src/service91/access.rs)
defines access and capability bits. The [numeric GET handler](../../../../mcu/apps/purifier/src/miio/numeric/service91.rs)
projects each available value, including the compiled version at `91:5`.
GET `91:1` enables [change reports](../../../../mcu/apps/purifier/src/miio/numeric/telemetry.rs)
for faults, curve context and available PM1.0 and PM10 fields, even on an
offline 4 Lite. A changing mean alone does not trigger a curve report.
Timely downlinks renew the session for 3 s. After expiry the original
report fields and cadence apply.

| Property | What to check on all three profiles |
| --- | --- |
| `91:2` | With curves ready, the [capability mask](../../../../docs/protocols/service-91/README.md#capability-bits) is 3906 before adding particle flags. It covers curves, Identify, external air, numeric domains, activated-carbon readback and Custom Bézier. The [identified H43 fixture](../../tests/segmented/air.rs) gives 3922. |
| `91:3`, `91:7` | The fault mask includes the motor latch, stale particles, storage faults and, on 4 Lite, stale climate. [Reset cause](../../tests/segmented/protection.rs) has no step or stop notes. A watchdog reset gives `"3,-,-"`. |
| `91:4–5`, `91:10–15` | Running image length and CRC, version and build, and the available local particle fields. The radio handshake still uses the original revision. |
| `91:21` | [Identify](../../tests/segmented/panel.rs) requests a chirp and alternates three dashes with a blank frame every 500 ms, even in standby. A 1–600 s request leaves power unchanged. Zero or peer loss cancels it. An open contact or latched stall takes priority. |
| `91:30–33` | [Curve tests](../../tests/segmented/curve.rs) read context, change parameters and check conditional writes against revisions, mode generations and open contacts. Manual mode is unavailable. |
| `91:50–58`, `91:60` | Read `91:50` alone after probing. [Private air commands](../../../../mcu/apps/purifier/src/miio/numeric/air.rs) handle three external sources under policy 2. A generic SET cannot register a source. The digits and local properties stay local. |
| `91:62–63` | The [dynamic range query](../../../../docs/protocols/service-91/README.md#numeric-domains) describes one GET or SET domain. GET `91:63` reads back the current activated-carbon choice. |

These profiles do not expose an MCU unique ID, pairing page, local gas
reading, UART diagnostic bridge or external source page. The simulated radio
exercises the MCU protocol only. It cannot verify Matter subscriptions.

## Settings

The [EEPROM owner](../../../../mcu/apps/purifier/src/runtime/cooperative/settings.rs)
advances one bus transaction in small steps. [Records](../../../../mcu/crates/purifier-storage/src/sparse.rs)
restore mode, buzzer, brightness and Favorite. The 4 Lite layout adds
temperature units and child lock. Power always starts off. A live command
supersedes only its own preference. The other preferences are restored
together after two consistent reads. The radio absorbs just those restored
fields into its baseline, preserving pending reports and events.
Readback confirms every write, including the independent filter checkpoint.
A failed transfer stops further writes. An invalid counter cannot replace
a valid preference. An erased 3C counter stays volatile.

The [host tests](../../../../mcu/crates/purifier-storage/src/sparse/tests.rs)
and [firmware scenarios](../../tests/segmented/storage.rs) cover startup
races, invalid records, delayed programming, protection of adjacent bytes
and failed readback. The [EEPROM layout](../../../../docs/apps/purifier/eeprom-layout.md)
documents the two counter formats. On 4 Lite the [writer](../../../../mcu/crates/purifier-storage/src/sparse.rs)
splits the four bytes at `0x0d` into three bytes followed by one at
`0x10`. The [page tests](../../tests/segmented/storage.rs) check 8-, 16-
and 32-byte page hypotheses and inject a refusal on the second write.
The physical page size remains unknown. The original controller can still
restore its own saved power request if installed again.

## Deliberate defects

From `mcu/`, run `cargo xtask sim-defects --segmented` for the three polled profiles.
The [common runner](../../../../mcu/xtask/src/defects.rs) tests each selected assertion
on the unmodified ELF before injecting one change at a time into an isolated copy.
CI divides this work into four shards. The [panel patches](../../defects/segmented/)
exercise the SysTick stop, unexpected external interrupts, contact,
tachometer, restart latch, key scanning and EEPROM. The [protection
scenarios](../../tests/segmented/protection.rs) distinguish a masked
interrupt inherited before startup from an unexpected interrupt during drive.
The [Auto scenarios](../../tests/segmented/curve.rs) follow a fresh reading
through the minute mean, a change in pollution and expiry during sensor loss.
They check the motor clock alongside the target and ramp reported at `91:30`.
The [particle](../../defects/cubic-wrong-wake.patch) and
[cooperative Auto](../../defects/external-expiry-ignored.patch) patches are shared with OLED.
Each defect must trigger its own assertion. A build error cannot satisfy the test.
The packer rejects the marked fault workspace. The fault runner uses ELFs.

## Limits

| Question | Evidence and remaining work |
| --- | --- |
| Auto timing | [Local Auto](../../../../docs/apps/purifier/auto-curve.md) follows fresh samples until the mean is valid. The fan timer buffers period changes while running. The 3C radio warm-up affects reporting only. |
| Safety | The simulated controller inhibits the clock on the open contact and latches missing feedback after six seconds. This is a conservative test policy. The SysTick stop requires unmasked interrupts. Confirm signal polarity, time limits, speed scaling, stop behaviour, watchdog and reset handling on a bench. |
| Segment display | Digit frames and the observed mode indicators are exercised. Controller part numbers, all icon meanings, buzzer patterns, brightness transitions and physical key behaviour still need qualification. |
| State | Only mapped preferences and filter usage are persisted. Verify EEPROM timing, endurance and page boundaries on a bench, including the four bytes starting at 0x0d on 4 Lite. |
| Loader and recovery | The reference files contain applications. They cannot establish actual loader entry, partition ownership, installation, backup or rollback. The unsigned [applications](../../../../docs/firmware/image-formats.md) are development artifacts. Retain the manufacturer's firmware on the device. |
