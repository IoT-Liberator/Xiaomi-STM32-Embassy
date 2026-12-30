# Segment display controllers in CortexSim

The [purifier controller](../../../../mcu/apps/purifier/src/lib.rs)
uses the same controller, settings requests, mode sequence and speed profiles
as the OLED runtime. [Polled inputs](../../../../mcu/apps/purifier/src/polled_inputs.rs)
feed the common particle decoder and freshness tracker. The [runtime](../../../../mcu/apps/purifier/src/runtime/segments/mod.rs)
uses the board's fan timer and a separate timer for the shared key chirp.
The [board maps](../../../../mcu/boards/purifier-boards/src/board/) select the wires.
The [entry](../../../../mcu/apps/purifier/src/runtime/segments/boot.rs) starts
from the packed program, remaps 48 vectors into SRAM and arms a 20 ms SysTick
deadline and a nominal 200 ms independent watchdog. CortexSim supplies a
synthetic loader area. [Protection scenarios](../../tests/segmented/protection.rs)
inject an undefined instruction, a blocked loop and a blocked loop with
interrupts masked. The masked case relies on the watchdog.

Both directions of the particle UART use the same [Cubic session](../../../../docs/DRIVER_PMS.md)
as the OLED boards. The dispatcher sends at most one command byte per pass.
The display shifts one byte per pass. [Circular DMA](../../../../mcu/boards/stm32f0-wiring/peripherals/uart/dma.rs)
preserves radio input during Auto calculations. A receive error invalidates
the current line through its delimiter. The [UART scenarios](../../tests/segmented/air.rs)
include concurrent reads and two full turns of the buffer. MIoT formatting borrows the parsed property batch
to avoid another copy on the 8 KiB stack. The [4 KiB diagnostic ring](../../../../docs/PARTICLE_DIAGNOSTICS.md)
would exceed available stack headroom. It is absent from these images.
The test records the deepest changed stack byte in a painted region. This
is a lower bound on stack use during the test, not a proof of worst-case use.

Run from the repository root with the pinned Rust toolchain.

```sh
(cd mcu && rustup target add thumbv6m-none-eabi)
(cd mcu && cargo test --locked -p purifier-boards -p purifier --test routes --test segmented)
sim/cortexsim/firmware/segmented/test.sh
```

[Host tests](../../../../mcu/apps/purifier/tests/segmented.rs) exercise adjacent
Auto anchors in both directions, Favorite limits, the two 3C key layouts,
4 Lite display wake, locked controls and rejected firmware update requests.
The radio peer checks both cloud and offline traffic, region replies, filter
defaults, freewheeling RPM, countdown steps and the order of the contact
event relative to the power report. A simulated cloud status is a UART
input. These tests make no connection to a remote service.
The [ARM scenarios](../../tests/segmented.rs) boot each packed program through its vector table,
reject all three update requests on the radio UART, resume normal polling
and receive H42, H43 and H44 samples on the other UART. With the radio silent,
the timer must follow the H44 floor and drop it after each sensor change. The tests compare the entire
flash before and after each refusal, check for unwanted fan starts and
EEPROM writes, and require an empty strict-access log. A stream of corrupt
frames must leave the last sample intact, then let it expire. Good frames
restore the reading and the Auto command. On 4 Lite a valid climate frame
must also restore the readings after a CRC error.
They observe the digits, timer output, touch of the mode key, filter door,
stalled feedback and recovery policy. Only 4 Lite uses the climate sensor.
The [private comparison](../../../comparison/README.md) runs an independent set
of common observations on each original and candidate.

An opening or a stall cancels a held Power key. Releasing it must
leave the fan stopped. A new press after closure or feedback recovery
must work. On 4 Lite both stops end the temporary display wake. A [motor latch](../../../../docs/SUPERVISOR.md) inhibits radio restart
after a watchdog reset or a stall across warm reset. These are candidate
safety policies tested in simulation.

## Stack use during a radio request

The [linker map](../../../../mcu/apps/purifier/segments.x) allows 8 KiB SRAM.
The 192-byte vector table, 32-byte radio receiver and four-byte motor latch
leave 7,964 bytes for the stack. The minute of particle history stays in
[PolledInputs](../../../../mcu/apps/purifier/src/polled_inputs.rs) so that an
atomic MIoT write can stage a copy of the appliance without copying the history.
The [control pass](../../../../mcu/apps/purifier/src/lib.rs) returns from
`clock_hz` before [Reply::service](../../../../mcu/apps/purifier/src/runtime/segments/radio.rs) needs its frame buffers.
[write_result](../../../../mcu/crates/miot-session/src/numeric.rs) stages the
write and formats every status into the caller's line before committing.
These functions stay out of line to limit overlapping stack allocations.
Recheck stack use on the compiled images when changing these boundaries.

## Radio behaviour

The [telemetry policy](../../../../mcu/apps/purifier/src/miot/telemetry.rs)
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
The filter values describe blank simulated storage and the 4 Lite reset action only.
Countdown expiry does not operate the motor. The 4 Lite rejects
values outside the unsigned 16-bit range instead of wrapping them. No
profile enables automatic MCU updates.

The [numeric link](../../../../mcu/apps/purifier/src/miot/mod.rs) offers
[service 91](../../../../docs/MIIO_EXTENSIONS.md#segment-panel-profiles)
for firmware identity, faults, particle fields and one external air source.
A successful 91:1 probe enables [reports](../../../../mcu/apps/purifier/src/miot/telemetry.rs)
only for PM1.0 (91:10) and PM10 (91:11). Valid downlink
traffic can renew the extension session. With no active session the original
report fields and cadence apply.

## Settings

The [EEPROM owner](../../../../mcu/apps/purifier/src/runtime/segments/settings.rs)
advances one bus transaction in small steps. [Records](../../../../mcu/crates/purifier-storage/src/segmented.rs)
cover mode, buzzer, brightness and Favorite. The indexed layout adds temperature
units. The direct RPM layout stores a little-endian CRC-16/XMODEM after each
value. The indexed layout stores individual bytes. Boot defaults to Off and
unlocked. Two matching reads and valid fields allow restoration before the first
local or radio change. Invalid records remain untouched. Each changed value is
read back after programming. The [host tests](../../../../mcu/crates/purifier-storage/src/segmented/tests.rs)
exercise concurrent startup commands and [local key priority](../../../../mcu/apps/purifier/src/segment_keys.rs). [CortexSim](../../tests/segmented/storage.rs)
checks inconsistent reads and delayed programming. Filter counters, power and lock bytes
are preserved. An original controller can restore its own saved power request.

## Deliberate defects

From `mcu/`, run `cargo xtask sim-defects --segmented` for the three polled profiles.
The [common runner](../../../../mcu/xtask/src/defects.rs) tests each selected assertion
on the unmodified ELF before injecting one change at a time into an isolated copy.
CI divides this work into four shards. The [panel patches](../../defects/segmented/)
exercise the SysTick stop, contact, tachometer, restart latch, key scanning and EEPROM.
The [particle](../../defects/cubic-wrong-wake.patch) and
[cooperative Auto](../../defects/external-expiry-ignored.patch) patches are shared with OLED.
Each defect must trigger its own assertion. A build error cannot satisfy the test.
Only the unmodified workspace can pack transfers. The fault runner uses ELFs.

## Limits

| Question | Evidence and remaining work |
| --- | --- |
| Auto timing | [Local Auto](../../../../docs/AUTO_CURVE.md) follows fresh samples until the mean is valid. The fan timer buffers period changes while running. The 3C radio warm-up affects reporting only. |
| Safety | The simulated controller inhibits the clock on the open contact and latches missing feedback after six seconds. This is a conservative test policy. The SysTick stop requires unmasked interrupts. Confirm signal polarity, time limits, speed scaling, stop behaviour, watchdog and reset handling on a bench. |
| Segment display | Digit frames and the observed mode indicators are exercised. Controller part numbers, all icon meanings, buzzer patterns, brightness transitions and physical key behaviour still need qualification. |
| State | Only the mapped preferences above are persisted. Physical EEPROM timing, endurance and unobserved data remain unknown. |
| Loader and recovery | The reference files contain applications. They cannot establish actual loader entry, partition ownership, installation, backup or rollback. The unsigned [applications](../../../../docs/IMAGE_FORMAT.md) are development artifacts. Retain the manufacturer's firmware on the device. |
