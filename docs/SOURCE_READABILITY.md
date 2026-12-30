# Reading a controller from request to physical output

**Can an accepted command start a motor?** A request alone cannot answer the question. Follow the input that produced it, the component that can refuse it and the observable output. The [contributor guide](../AGENTS.md) defines the ownership boundaries. These examples show how to read across them.

## When does a restart request take effect?

On the 3H, a stalled fan can remain inhibited across a warm reset. [Boot state](../mcu/boards/purifier-boards/src/boot/retained_state/ram.rs) retains the latch in RAM. In the [shared motor supervisor](../mcu/apps/purifier/src/motor.rs), `MotorPort::report` records latch changes. On startup, `supervisor_task` restores the latch before the first motor pass. A power-on reset has different semantics.

With the fault displayed and door closed, holding Touch for three seconds and [releasing it](../mcu/crates/ui/src/keys/panel/release.rs) offers a restart. The [press handler](../mcu/crates/ui/src/keys/panel.rs) consumes the pending action. Only Touch before the deadline emits the effect. The [gesture test](../mcu/crates/ui/tests/gestures.rs) compares 4,999 ms with 5,000 ms without a timer tick between edges. A test that advanced the timer throughout the wait could miss an error in the edge handler.

[Panel effects](../mcu/apps/purifier/src/ui/effects.rs) reach the [supervisor pass](../mcu/crates/purifier-core/src/motor.rs) through a one-shot request. [The motor resource](../mcu/boards/purifier-boards/src/resources/motor.rs) still checks contacts before applying drive. A gesture test proves the timing of the request. Evidence of motor motion requires an observation beyond that test.

## Which reading drives Auto?

Start with [the curve pass](../mcu/crates/purifier-runtime/src/curve_run.rs).
The local mean and a fresh coarse index enter separately. [Cooperative Auto](../mcu/crates/external-air/src/control.rs)
compares demands before [the ramp](../mcu/crates/purifier-core/src/demand_ramp.rs)
limits the rate of change. For example, a remote PM2.5 maximum can come from
one source while another provides the winning coarse floor. Trace the cap
and the conversion back to RPM before following the timer. The [hardware
registry](../mcu/crates/purifier-models/src/lib.rs) identifies which
peripherals need a separate route on a different board.

## Can restoration overwrite a live command?

Every OLED image enters [the same runtime](../mcu/apps/purifier/src/runtime/ports.rs).
The 3H has to accept commands during the full EEPROM read. The
[shared bus](../mcu/apps/purifier/src/runtime/shared_bus.rs) lets climate samples
and tag reads in between two chunks of that read. The [settings adapter](../mcu/apps/purifier/src/storage/settings/full_image.rs)
restores only fields untouched by live requests. Boards that read a
[prefix](../mcu/apps/purifier/src/storage/settings/prefix.rs) complete restoration
before their first control pass.

Follow both paths into [the same writer](../mcu/crates/purifier-storage/src/sync.rs).
A [layout](../mcu/crates/purifier-storage/src/layout.rs) defines which fields
can change. A successful bus transaction alone cannot confirm the bytes
stored on the device. Inspect the readback and the [failure cases](../mcu/crates/purifier-storage/tests/sync.rs).

On [segment panels](../mcu/apps/purifier/src/runtime/segments/settings.rs),
one nonblocking owner restores the preference group only before the first
local or radio change. Follow the [independent filter record](../mcu/crates/purifier-storage/src/segmented/filter.rs)
and [readback failures](../mcu/crates/purifier-storage/src/segmented/tests.rs)
separately. A valid usage counter cannot authorize restoring stale preferences.

## Who receives a firmware update?

An accepted MIIO update request inhibits demand. The [application](../mcu/apps/purifier/src/runtime/update.rs) selects the transfer mechanism. On 3H the loader receives the file after reset. On Elite the running application receives and verifies the file before writing the mark. On 4, 4 Pro and Smartmi the application requests the loader through a page mark.

The [3H scenarios](../sim/cortexsim/tests/update/slot_flag.rs) observe the flag and reset. The [Elite scenarios](../sim/cortexsim/tests/update/receiver.rs) distinguish a complete file from an interrupted transfer. The [page mark tests](../sim/cortexsim/tests/update/page_mark.rs) observe the flash change and reset on 4, 4 Pro and Smartmi. The separate [original firmware tests](../sim/stock-bootloader/README.md) cover startup on all eight profiles across seven models. The [segmented-panel scenarios](../sim/cortexsim/tests/segmented.rs) require a negative reply to all three update requests. Only the 3H capture contains a loader, so power loss during loader operation on the other boards remains untested. Record the selector, firmware revision, image format and test environment when comparing results. See [transfer details](UPDATE_ENTRY.md) and [runs on equipment](UNITS.md).

## Ten browsing questions

1. How does the build command for 3H reach its firmware entry point?
2. How does Auto on 3H turn a particle reading into motor pulses and timer registers?
3. Where do door, lid and tachometer events enter, and what can stop the drive immediately?
4. What stops the motor if the supervisor stalls?
5. How does a motor fault survive a reset and how is it cleared locally?
6. How are saved settings restored, concurrent startup commands preserved and writes read back?
7. Where are particle frames validated, aged and rejected after corruption?
8. How does MIIO GET 91:5 become a reply, and where do the version and build identifier originate?
9. How do 3H and Elite hand over an update, and where are the respective scenarios?
10. For a concrete new model, which firmware and regression files must change? State what hardware is shared, identify additional integration points for a different design and record what remains unknown.

## How to assess a first reading

The question is whether a newcomer can explain a decision from the source and find its evidence. Give each independent reader a clean checkout at the stated revision and the ten questions alone. Keep previous reports, design discussions and worked examples out of the brief.

**Orientation.** Spend two minutes with the root and README. Predict the role of every top-level directory before opening each one. Record mismatches.

**Navigation.** Before each question, write the expected location. Count listing the root as step one. Open one directory, file or page at a time. Count returns and wrong turns. Follow known paths directly. Use no search, index, script, auxiliary guide or prior answer. Tests and executable data are source. Stop after 15 openings. Record an incomplete explanation as missing. Preserve any overrun as a protocol deviation, never as a pass.

**Judgment.** Record the numbered path, decisive symbols or passages, steps, found status, first intuition, logical location (yes, partial or no), and the ideal location with a reason. A location is logical when names and ownership explain the next step without historical knowledge. Mark it partial when the reader must guess an unexplained relationship or correct a misleading cue. Score discovery, prediction and location separately per reader. The aim is 10/10 in all three, with no partial judgments. Keep the question and its assumptions stable when comparing revisions.

**Structural review.** Freeze the routes before using tools. Inspect the root, modules, dependencies, tools, tests, documentation and public interfaces. Examine the 15 largest source files and 15 longest functions, or all if fewer. State the counting method and distinguish generated material. Where the project contains only prose, inspect the largest documents and their sections and report the absence of functions. Length guides inspection. A repeated fragment requires judgment about ownership and independence.

**Report.** Give the revision, environment, commands, results, limitations and raw routes. Separate observation, inference and open questions. Order findings by the difficulty for a new contributor. Explain what to keep, sketch the target structure and propose at most eight moves. For each, estimate the benefit, effort, files moved, public API impact and risk. Rerun affected regressions after changes and repeat the reading with new readers. Never infer device behaviour from a green build.
