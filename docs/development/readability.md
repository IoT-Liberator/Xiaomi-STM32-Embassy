# Reading a controller from request to physical output

**Can an accepted command start a motor?** A request alone cannot answer the question. Follow the input that produced it, the component that can refuse it and the observable output. The [contributor guide](../../AGENTS.md) defines the ownership boundaries. These examples show how to read across them.

## When does a restart request take effect?

On the 3H, a stalled fan can remain inhibited across a warm reset. [Boot state](../../mcu/boards/purifier-boards/src/boot/retained_state/ram.rs) retains the latch in RAM. In the [shared motor supervisor](../../mcu/apps/purifier/src/motor/interrupt.rs), `MotorPort::apply` records latch changes before commanding the driver. On startup, `supervisor_task` restores the latch before the first motor pass. A power-on reset has different semantics.

With the fault displayed and door closed, holding Touch for three seconds and [releasing it](../../mcu/crates/ui/src/keys/panel/release.rs) offers a restart. The [press handler](../../mcu/crates/ui/src/keys/panel.rs) consumes the pending action. Only Touch before the deadline emits the effect. The [gesture test](../../mcu/crates/ui/tests/gestures.rs) compares 4,999 ms with 5,000 ms without a timer tick between edges. A test that advanced the timer throughout the wait could miss an error in the edge handler.

[Panel effects](../../mcu/apps/purifier/src/ui/effects.rs) reach the [supervisor pass](../../mcu/crates/purifier-core/src/motor.rs) through a one-shot request. The [request mailbox](../../mcu/crates/purifier-runtime/src/motor.rs) checks the latched fault and contacts at both ends of that handoff. [The motor resource](../../mcu/boards/purifier-boards/src/resources/motor.rs) still checks contacts before applying drive. A gesture test proves the timing of the request. Evidence of motor motion requires an observation beyond that test.

## Which reading drives Auto?

Start with [the curve pass](../../mcu/crates/purifier-runtime/src/curve_run.rs).
The local mean and a fresh coarse index enter separately. [Cooperative Auto](../../mcu/crates/external-air/src/control.rs)
compares demands before [the ramp](../../mcu/crates/purifier-core/src/demand_ramp.rs)
limits the rate of change. For example, a remote PM2.5 maximum can come from
one source while another provides the winning coarse floor. Trace the cap
and the conversion back to RPM before following the timer. The [board
declarations](../../mcu/boards/purifier/) identify which
peripherals need a separate route on a different board.

## Can restoration overwrite a live command?

The [controller](../../mcu/crates/purifier-core/src/controller.rs) remembers
which fields an accepted command touched, including commands that repeat
a default. Every OLED image starts the same [settings owner](../../mcu/apps/purifier/src/storage/settings.rs)
and [EEPROM worker](../../mcu/apps/purifier/src/storage/eeprom.rs).
On 3H the long image read can overlap operator commands and climate
sampling. Profiles with auxiliary settings or gas history wait for the
initial read to finish or fail before the first input poll.
The [reader task](../../mcu/apps/purifier/src/storage/tag_task.rs) can
initialize its chip first. The [control loop](../../mcu/apps/purifier/src/runtime/control.rs)
waits for the initial settings read to finish before requesting a tag scan.

A [layout](../../mcu/crates/purifier-storage/src/layout.rs) defines which
fields can change. A successful bus transaction alone cannot confirm
the bytes stored on the device. Inspect [the verified writer](../../mcu/crates/purifier-storage/src/sync.rs)
and the [failure cases](../../mcu/crates/purifier-storage/tests/sync.rs).

On [segment panels](../../mcu/apps/purifier/src/runtime/cooperative/settings.rs),
the polled owner uses the same arbitration while restoring the verified
group. Follow [a mode key press during startup](../../sim/cortexsim/tests/segmented/storage.rs)
to see which value is written back and which preferences survive.
The [filter record](../../mcu/crates/purifier-storage/src/sparse/filter.rs)
is verified separately.

## Who receives a firmware update?

An accepted MIIO update request inhibits demand. The [application](../../mcu/apps/purifier/src/runtime/update.rs) selects the transfer mechanism. On 3H the loader receives the file after reset. On Elite the running application receives and verifies the file before writing the mark. On 4, 4 Pro and Smartmi the application requests the loader through a page mark.

The [3H scenarios](../../sim/cortexsim/tests/update/slot_flag.rs) observe the flag and reset. The [Elite scenarios](../../sim/cortexsim/tests/update/receiver.rs) distinguish a complete file from an interrupted transfer. The [page mark tests](../../sim/cortexsim/tests/update/page_mark.rs) observe the flash change and reset on 4, 4 Pro and Smartmi. The separate [original firmware tests](../../sim/stock-bootloader/README.md) cover startup on all eight profiles across seven models. The [segmented-panel scenarios](../../sim/cortexsim/tests/segmented.rs) require a negative reply to all three update requests. Only the 3H capture contains a loader, so power loss during loader operation on the other boards remains untested. Record the selector, firmware revision, image format and test environment when comparing results. See [transfer details](../firmware/update-entry.md) and [runs on equipment](../validation/units.md).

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

## Ten architecture questions

Use this set for a first reading of the declarations. Keep the application
questions above available for a separate assessment.

1. Which declaration connects a Mi Air Purifier 3H to its physical board?
2. Which components share I²C1 on that board?
3. How fast does the OLED bus run and which constraint determines the rate?
4. Which declaration changes the requested system clock? What determines whether the request is valid?
5. Where are the motor calibration and corresponding airflow curve?
6. Which execution strategy does the 4 Lite select?
7. Where do motor commands pass through supervision and the independent stop path?
8. What selects the application origin and the size of its slot?
9. How do the file for distribution and the bytes received by the loader differ?
10. Which files need a change for another product using existing components? Separate declarations from independent test evidence.

## How to assess a first reading

The question is whether a newcomer can explain a decision from the source and find its evidence. Give each independent reader a clean checkout at the stated revision and the ten questions alone. Keep previous reports, design discussions and worked examples out of the brief.

**Orientation.** Spend two minutes with the root and README. Predict the role of every top-level directory before opening each one. Record mismatches.

**Navigation.** Before each question, write the expected location. Count listing the root as step one. Open one directory, file or page at a time. Count returns and wrong turns. Follow known paths directly. Use no search, index, script, auxiliary guide or prior answer. Tests and executable data are source. Stop after 15 openings. Record an incomplete explanation as missing. Preserve any overrun as a protocol deviation, never as a pass.

**Judgment.** Record the numbered path, decisive symbols or passages, steps, found status, first intuition, logical location (yes, partial or no), and the ideal location with a reason. A location is logical when names and ownership explain the next step without historical knowledge. Mark it partial when the reader must guess an unexplained relationship or correct a misleading cue. Score discovery, prediction and location separately per reader. The aim is 10/10 in all three, with no partial judgments. Keep the question and its assumptions stable when comparing revisions.

**Structural review.** Freeze the routes before using tools. Inspect the root, modules, dependencies, tools, tests, documentation and public interfaces. Examine the 15 largest source files and 15 longest functions, or all if fewer. State the counting method and distinguish generated material. Where the project contains only prose, inspect the largest documents and their sections and report the absence of functions. Length guides inspection. A repeated fragment requires judgment about ownership and independence.

**Report.** Give the revision, environment, commands, results, limitations and raw routes. Separate observation, inference and open questions. Order findings by the difficulty for a new contributor. Explain what to keep, sketch the target structure and propose at most eight moves. For each, estimate the benefit, effort, files moved, public API impact and risk. Rerun affected regressions after changes and repeat the reading with new readers. Never infer device behaviour from a green build.
