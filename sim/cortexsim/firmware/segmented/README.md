# Segment display controllers in CortexSim

The [purifier controller](../../../../mcu/apps/purifier/src/lib.rs)
uses the same controller, settings requests, mode sequence and speed profiles
as the OLED runtime. [Polled inputs](../../../../mcu/apps/purifier/src/polled_inputs.rs)
feed the common particle decoder and freshness tracker. A six-second loss of
feedback inhibits drive in the polling loop. A blocked loop has no independently
qualified cutoff on these boards. The [board maps](../../../../mcu/boards/purifier-boards/src/board/)
select the wires. The [reset entry](src/main.rs) binds simulated peripherals
to the controller. It waits indefinitely without the simulator's reserved
SRAM marker. The loader vectors supplied by CortexSim are synthetic.

Both directions of the particle UART use the same [Cubic session](../../../../docs/DRIVER_PMS.md)
as the OLED boards. The dispatcher sends at most one command byte per pass.
The display also shifts one byte per pass, leaving the radio receiver a chance
to run between panel bytes. MIoT formatting borrows the parsed property batch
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
The [ARM scenarios](../../tests/segmented.rs) boot each ELF through its vector table,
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
must work. On 4 Lite both stops end the temporary display wake. These
are candidate safety policies tested in simulation.

## Stack use during a radio request

The [linker map](sim.x) reserves the first word of the 8 KiB SRAM for the
simulator. The minute of particle history stays in
[PolledInputs](../../../../mcu/apps/purifier/src/polled_inputs.rs) so that an
atomic MIoT write can stage a copy of the appliance without copying the history.
The [control pass](../../../../mcu/apps/purifier/src/lib.rs) returns from
`clock_hz` before [Reply::service](src/radio.rs) needs its frame buffers.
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

The RPM readout uses measured feedback, including coast-down. The filter
values describe blank simulated storage and the 4 Lite reset action only.
Countdown expiry does not operate the motor. The 4 Lite simulation rejects
values outside the unsigned 16-bit range instead of wrapping them. No
profile enables automatic MCU updates.

The [read-only service 91 implementation](../../../../mcu/apps/purifier/src/miot/mod.rs)
answers GET for the version (91:1), capability mask (91:2), PM1 and PM10
(91:10 and 91:11), sensor fan (91:12), sensor format (91:14) and H44
coarse index (91:15), subject to sample and sensor availability. No serial
number is exposed. A successful 91:1 probe enables [reports](../../../../mcu/apps/purifier/src/miot/telemetry.rs)
on these channels under the profile’s normal report policy. Valid downlink
traffic can renew the extension session. With no active session the original
report fields and cadence apply.

## Deliberate defects

From `mcu/`, run `cargo xtask sim-defects --segmented` to reproduce
the segment panel CI job. The [runner](../../../../mcu/xtask/src/defects/segmented.rs)
first requires a passing scenario on every unmodified profile. It then
builds the ELF from an isolated copy with one defect at a time. The
[panel patches](../../defects/segmented/) disable the SRAM check, the contact stop or
the reaction to lost feedback. The [checksum patch](../../defects/pm-checksum-ignored.patch)
also runs on the five OLED controllers. All three profiles must fail at
the named assertion for each defect. A build error cannot satisfy the test.
The simulation images never enter the product registry or packer.

## Limits

| Question | Evidence and remaining work |
| --- | --- |
| Auto timing | [Local Auto](../../../../docs/AUTO_CURVE.md) follows fresh samples until the mean is valid. The fan timer buffers period changes while running. The 3C radio warm-up affects reporting only. |
| Safety | The simulated controller inhibits the clock on the open contact and latches missing feedback after six seconds. This is a conservative test policy. The OLED controllers' independent hardware deadline has not been established for STM32F0. Confirm signal polarity, time limits, speed scaling, stop behaviour, watchdog and reset handling on a bench. |
| Segment display | Digit frames and the observed mode indicators are exercised. Controller part numbers, all icon meanings, buzzer patterns, brightness transitions and physical key behaviour still need qualification. |
| State | Settings are volatile. The STM32F0 EEPROM layouts, busy timing, record validation and restore sequence remain incomplete. The tests require zero writes. Only settings on the OLED controllers have a persistence implementation. |
| Loader and recovery | The reference files contain applications. They cannot establish actual loader entry, partition ownership, installation, backup or rollback. The simulation ELF has no package or release selector. Retain the manufacturer's firmware on the device. |
