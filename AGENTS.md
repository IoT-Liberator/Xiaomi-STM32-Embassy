# Xiaomi STM32 Embassy contributor guide

## Declarative architecture

> **Declare what exists, specify what is required, derive everything else.**
>
> Declare facts, capabilities, constraints and policies. Implement algorithms, state transitions and hardware operations in reusable code.
>
> A component's behavior must never be inferred from an unrelated hardware characteristic. Declare the capability or policy that actually determines that behavior.
>
> Hardware, capabilities, constraints and product characteristics shall be described declaratively, each at its natural level of abstraction and with a single authoritative source.
>
> Every configuration that can be derived from these declarations shall be computed automatically at the earliest appropriate stage in the system's lifecycle. Prefer build-time derivation for embedded firmware. Use runtime derivation when hardware discovery, interchangeable components, negotiated capabilities or changing operating conditions require it.
>
> A configuration change shall propagate automatically to every dependent component without requiring unrelated changes to application logic, drivers or other hardware descriptions.
>
> Each architectural layer shall express its responsibilities in the vocabulary of its domain. Implementation details belong at the lowest appropriate level of abstraction.
>
> A competent engineer unfamiliar with the project and its implementation language should be able to understand the appliance, its hardware topology and its capabilities by browsing the corresponding declarations.
>
> Adding a product assembled from supported components should require only declarations. Changing an independent hardware parameter should require changing only its declaration.
>
> **The source tree should describe the machine as it exists, independently of the order in which we learned to build it.**

## Type-safe configuration

> **Make invalid configurations unrepresentable.**
>
> Each application shall expose only the configurations it can meaningfully implement.
>
> Shared abstractions must preserve domain-specific constraints and exhaustive handling of valid states.
>
> Express mutually exclusive alternatives through types. Avoid combinations of independent flags that permit contradictory configurations.
>
> Configuration errors that can be detected before execution shall be reported before execution, with actionable diagnostics.

## Product identity and execution environment

> **A product declaration describes the appliance independently of the environment in which its firmware is built, tested or executed.**
>
> Simulation, debugging, instrumentation, optimization and distribution are build concerns. They shall never alter the identity or hardware description of a product.
>
> A simulated peripheral shall implement the contract of its physical counterpart. Unknown hardware characteristics shall remain explicitly unknown until supported by evidence.
>
> The same product declaration shall serve firmware construction, simulation, verification and documentation.

## Board declarations

> **A board declaration is a readable electrical schematic.**
>
> Declare each physical bus together with its controller, pins, electrical constraints and attached devices. Declare each device's selected address, chip-select and associated control signals alongside its attachment.
>
> Drivers own component capabilities and constraints. The build system derives the effective configuration from the processor, board and attached devices.
>
> A reader must be able to reconstruct the physical topology of a board from its declaration alone, without following aliases, inspecting driver implementations or consulting generated output.
>
> Allocate internal resources automatically wherever the choice preserves the physical and timing contracts. Declare a validated constraint at the component that requires it. Keep the physical owner, the active electrical function and the HAL binding separate. Resolve one exclusive static plan before any peripheral is claimed. Two simultaneous claims conflict even when they have the same owner.

Write one `board!` declaration per assembly, sharing a schematic between revisions that differ only in selected connections. Use the same physical vocabulary for each family. Name outputs by role, group channels with a common electrical contract and derive their indexes. Transport buffer sizes belong to the transport. A timer setup value used only while its output is disabled belongs to the driver.

## Physical and virtual assemblies

> **CortexSim models components. Ambassador describes assemblies.**
>
> Physical and virtual assemblies shall derive their topology from the same authoritative hardware declarations.
>
> A simulated component receives its configuration from the consumer. Appliance identity, calibration, wiring, peripheral population and application behavior belong to the appliance repository.
>
> Independent validation fixtures shall retain enough separate evidence to detect errors in the declared topology.

## Application boundaries

Start with the [product directory](docs/products/README.md). Keep identity,
operating limits and protocol choices in [products](mcu/products/), wiring
in [boards](mcu/boards/) and core, clock and memory capabilities in
[processors](mcu/processors/). Trace a change through the [source map](docs/development/source-map.md).
Use `cargo xtask inspect --product mb3` from `mcu/` to see the resolved configuration.

All OLED purifier boards return [Ports](mcu/boards/purifier-boards/src/resources/mod.rs) and enter [the same startup](mcu/apps/purifier/src/runtime/ports.rs). Use the [settings codec](mcu/crates/purifier-storage/src/layout.rs) for EEPROM field layouts. Organize application and simulation code by responsibility. Share the test setup and assertions for a behaviour across every board that implements it. Explain hardware or protocol constraints where the execution paths diverge.

The [cooperative runtime](mcu/apps/purifier/src/runtime/cooperative/) binds the
STM32F0 maps for 3C and 4 Lite. Reuse the controller, motor supervisor, particle
decoder, settings requests and air processing across all seven purifiers.
Keep radio timings in [protocol profiles](docs/protocols/miot/README.md).
All eight profiles build native transfers. Run the same packed application in
[CortexSim](sim/cortexsim/). Only the isolated defect harness loads mutated ELFs.
Keep unqualified images in development artifacts and outside the installer.

Preserve the motor supervisor's independence from display, host and storage tasks. A command requests motion. The motor path checks the interlocks before applying it. Keep register expectations and simulator fixtures independent from the values under test. See [local validation](docs/validation/README.md), [simulation limits](docs/simulation/README.md) and [physical runs](docs/validation/units.md) for the scope of each result.

## First reading and evidence

Write public code, comments and documentation in English. A contributor should be able to trace a decision by opening the most natural directory, reading the start of a file and following its calls. Name concepts consistently in domain terms. Keep ticket numbers, development stages and superseded names in history. Explain why a constraint exists, including its units and scope where relevant.

Before adding a rule or a data table, locate its owner and check the other applications. Share the implementation. Keep independent test expectations independent. Remove displaced copies, dead options and obsolete instructions. Keep interfaces small, preserve supported callers and version external contracts. Represent variation through capabilities or data. Isolate platform I/O from policy.

For a technical claim, give the conditions, mechanism, observable result, reproducible evidence and limitations. Distinguish reading source, running a test and observing a device. Report contradictory results, skipped cases and unresolved assumptions. Never turn an inferred value into a measurement.

Use the [source readability method](docs/development/readability.md) for a fresh review. Aim for ten of ten complete routes, ten correct first intuitions and ten logical locations per reader. A partial rating remains visible even when the target was found. Preserve the raw routes and compare the benefit of each proposed move with its cost and risk.
