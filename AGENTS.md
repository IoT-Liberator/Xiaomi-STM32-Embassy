# Xiaomi STM32 Embassy contributor guide

A product selector names an image. Hardware determines the pins, clocks and loader. Keep the [product registry](mcu/crates/purifier-models/src/lib.rs), [application](mcu/apps/purifier/src/lib.rs), [pin maps](mcu/boards/purifier-boards/src/board/) and [drivers](mcu/boards/purifier-boards/src/drivers/) responsible for their own decisions. Keep one application per appliance family. A purifier without a panel belongs in the same family as one with a panel.

All OLED purifier boards return [Ports](mcu/boards/purifier-boards/src/resources/mod.rs) and enter [the same startup](mcu/apps/purifier/src/runtime/ports.rs). Put physical differences in pin maps and [EEPROM layouts](mcu/crates/purifier-storage/src/layout.rs). Organize application and simulation code by responsibility. Share the test setup and assertions for a behaviour across every board that implements it. Explain hardware or protocol constraints where the execution paths diverge.

The [segment runtime](mcu/apps/purifier/src/runtime/segments/) binds the
STM32F0 maps for 3C and 4 Lite. Reuse the controller, motor supervisor, particle
decoder, settings requests and air processing across all seven purifiers.
Keep radio timings in [protocol profiles](mcu/crates/profiles/src/segmented.rs).
All eight profiles build native transfers. Run the same packed application in
[CortexSim](sim/cortexsim/). Only the isolated defect harness loads mutated ELFs.
Keep unqualified images in development artifacts and outside the installer.

Preserve the motor supervisor's independence from display, host and storage tasks. A command requests motion. The motor path checks the interlocks before applying it. Keep register expectations and simulator fixtures independent from the values under test. See [local validation](docs/LOCAL_VALIDATION.md), [simulation limits](docs/SIMULATION.md) and [physical runs](docs/UNITS.md) for the scope of each result.

## First reading and evidence

Write public code, comments and documentation in English. A contributor should be able to trace a decision by opening the most natural directory, reading the start of a file and following its calls. Name concepts consistently in domain terms. Keep ticket numbers, development stages and superseded names in history. Explain why a constraint exists, including its units and scope where relevant.

Before adding a rule or a data table, locate its owner and check the other applications. Share the implementation. Keep independent test expectations independent. Remove displaced copies, dead options and obsolete instructions. Keep interfaces small, preserve supported callers and version external contracts. Represent variation through capabilities or data. Isolate platform I/O from policy.

For a technical claim, give the conditions, mechanism, observable result, reproducible evidence and limitations. Distinguish reading source, running a test and observing a device. Report contradictory results, skipped cases and unresolved assumptions. Never turn an inferred value into a measurement.

Use the [source readability method](docs/SOURCE_READABILITY.md) for a fresh review. Aim for ten of ten complete routes, ten correct first intuitions and ten logical locations per reader. A partial rating remains visible even when the target was found. Preserve the raw routes and compare the benefit of each proposed move with its cost and risk.
