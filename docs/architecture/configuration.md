# Read a product declaration

From `mcu/`, run `cargo xtask inspect --product mb3 --explain`. This resolves the
commercial name, radio identity, board, clocks, buses, peripheral
assignments and native image layout. It also works for `ca4` and `za3` through `za5`, which describe
simulation probes. Only the eight purifier configurations have packable
applications.

```mermaid
flowchart TD
    Selector["Product selector"] --> Spec["Declaration in products/"]
    Spec --> Identity["Nameplate and radio name"]
    Spec --> PCB["Board and processor"]
    Spec --> Application["Application settings"]
    PCB --> Buses["Physical buses, pins and attachments"]
    Buses --> Timings["Resolve clocks and bus timings"]
    Drivers["Component constraints"] --> Timings
    Protocol["Serial protocol parameters"] --> Timings
    Timings & Buses --> Plan["Resolve one active peripheral plan"]
    Plan --> Peripherals["Apply typed HAL or register bindings"]
    Plan --> Inspect["xtask inspect"]
    Buses --> Virtual["Virtual assembly"]
    Application --> Profile["Control and presentation"]
    Spec --> Loader["Loader and startup"]
    Loader --> Link["Generated linker files"]
    Peripherals & Profile & Link --> ELF["Checked application ELF"]
    Identity --> ELF
```

## A worked example

| Question | Where to look |
| --- | --- |
| Which Mi Air Purifier 3H is this? | [mb3/mod.rs](../../mcu/products/purifier/mb3/mod.rs) selects the appliance and its AC-M6-B01 assembly. The [protocol profile](../../mcu/products/purifier/mb3/protocol.rs) supplies the factory radio contract. |
| What does it do? | [Motor speeds and airflow](../../mcu/products/purifier/mb3/motor.rs), [outputs](../../mcu/products/purifier/mb3/outputs.rs) and [key roles](../../mcu/crates/ui/src/keys/layout.rs) describe the choices used by the [control pass](execution.md). |
| What is connected? | The [board declaration](../../mcu/boards/purifier/ac_m6_b01.rs) groups buses, fitted parts, motor and cutoff, buttons, interlocks, indicators and reserved pins. |
| What is derived? | [Bus clocks](clock-tree.md), the [resource plan](resources.md) and [memory layout](memory-layout.md) are shared by the build and inspection tools. |

## Read the electrical schematic

Start with the [`board!` declaration](../../mcu/boards/board.rs). A single
assembly begins with its identity and processor. The `revisions` form groups
variants that share wiring. Only their differences appear above the common
connections. A board groups each physical bus with its controller, pins,
electrical constraints and attachments. It places each selected I²C address,
SPI chip-select and device control line next to the relevant attachment.
See [3H](../../mcu/boards/purifier/ac_m6_b01.rs) and
[Elite](../../mcu/boards/purifier/meb1_board.rs) for OLED examples.
The [3C assemblies](../../mcu/boards/purifier/three_c.rs) share a schematic
with revision-specific key order. [4 Lite](../../mcu/boards/purifier/rmb1_board.rs)
declares separate I²C controllers for storage and climate. The segmented
panel links use GPIO. The [fan](../boards/fan/README.md) and
[humidifier](../boards/humidifier/ca4.md) declarations record
observed connections and keep unidentified peers explicit.

The same pin and signal names feed [typed peripheral bindings](../../mcu/boards/purifier/connections.rs),
[cooperative register bindings](../../mcu/boards/purifier/segment_schematic.rs)
and [partial hardware descriptions](../../mcu/boards/stm32f0-wiring/probe.rs).
Each adapter accepts the connections it can implement. The [resource plan](resources.md) distinguishes physical
ownership, the selected electrical function and the adapter binding. [Drivers](../../mcu/crates/drivers/timing.rs) describe
device constraints and supported addresses. The attachment selects the
seven-bit address. The [I²C resolver](../../mcu/crates/bus-config/src/i2c.rs)
checks the controller and address together. An address can be reused on a
different controller. Two devices on the same controller cannot share it.
The [processor description](../../mcu/processors/lib.rs) supplies available
clock configurations. Serial timing uses the selected protocol's baud rate.

The [buffered adapter](../../mcu/apps/purifier/src/runtime/ports.rs)
owns one [shared bus](../../mcu/apps/purifier/src/runtime/shared_bus.rs)
per physical controller. Its two ownership slots limit it to two buses, even
on a processor with a third controller. The EEPROM, tag reader, climate sensor, gas sensor
and touch reader each receive the bus selected by their role. On AC-M6-B01
an interrupt wakes the dedicated touch sampler. On Elite the key scan uses
a latched interrupt and the line level to decide when to read touch status.
The [virtual assembly](../../sim/cortexsim/assembly/topology/attachments.rs)
resolves the same roles. The [wiring fixtures](../../sim/cortexsim/wiring_reference.rs)
independently check the fitted configurations.

An SHT4x attachment declares the acquisition delay and how to handle
a full-scale word (`0xFFFF`). The [product](../../mcu/products/purifier/meb1/mod.rs)
selects [publication precision](../drivers/sensors/climate.md) separately.
Neither setting applies to a continuous SHT3x or an empty position.
A fitted gas sensor and an optional feature probe share the same driver.
The probe alone does not identify a fitted sensor.

The register adapter finds the EEPROM and optional climate attachment by
role in the board’s physical bus list. It drives those transactions through
separate state machines. They require separate controllers because they
have no shared bus arbiter. The [product checks](../../mcu/products/purifier/catalogue.rs)
reject conflicting owners, missing panel wires, incompatible speaker
waveforms and upper contacts without a matching input.

## Building one selection

The [selector registry](../../mcu/products/purifier/registry.rs) supplies
both [build selection](../../mcu/products/purifier/selection.rs) and
[typed dispatch](../../mcu/products/purifier/selectors.rs). Host tools
enumerate all declarations. In a controller build only the active product
module and its shared definitions are compiled. The display dependency is
optional. A 4 Lite build has neither a grayscale framebuffer nor the OLED
font and art crate.

An installed sensor is a runtime input. A new measurement can change the
available channels without changing the product, its stored calibration or
the factory property addresses. Service 91 carries the [extensions](../protocols/service-91/README.md).
The [application](../../mcu/apps/purifier/src/lib.rs) keeps the measured and
effective values separate.

## Substituting one component

The [declaration](../../mcu/products/purifier/catalogue.rs) keeps the drive,
speed table, treatment stages, input roles, presentation, EEPROM codec and
radio profile separate. A 32-bit timer can generate an unprescaled whole-Hz
waveform. The register driver derives a prescaled waveform for the same
command units. The [binding check](../../mcu/products/purifier/catalogue.rs)
reports a missing timer, bus, wake source or adapter before linking.

The [particle control line](../../mcu/boards/purifier/mod.rs) permits a
specific set of operations. The AC-M6-B01 permits a recovery pulse but has
no demonstrated duty cycle. On the two 3C revisions and 4 Lite, a startup
level or an unknown pin gives no permission to toggle it. Boards that
schedule sensor operation declare a recovery interval separately.

The [composition tests](../../mcu/products/purifier/tests/composition.rs)
use a direct-RPM map with a full EEPROM layout and retain the same keys
with alternate artwork or no screen. The
[UART tests](../../mcu/crates/link-service/tests/numeric_buffered.rs)
distinguish requested and measured RPM. This exercises component reuse.
It does not qualify a new radio protocol on a physical product. In
particular, the two [numeric sessions](../../mcu/products/purifier/numeric.rs)
share addresses and value contracts. `Session::Buffered` binds
`NumericProperties` to the queued polling and change-reporting service.
`Session::Factory` uses timed snapshots and implements the factory
countdown, independent display switch, region echo or filter action where
the selected layout defines them. When that timed session runs on buffered
hardware, it owns polling and acknowledgements. A solicited command can
[delegate Service 91](../../mcu/crates/miio-device/src/device/delegated.rs)
to the same [controller link](../../mcu/crates/link-service/src/host_link.rs)
that supplies the queued protocol. The Factory schedule alone cannot arm
the extensions or authorize sensor transmission.

The [standalone trial](../../sim/cortexsim/fixtures/composition/README.md)
adds one registry entry for the AC-M6-B01 in a temporary copy. It exercises
a queued numeric session with and without an OLED, then two timed Factory
sessions on the same board. Direct RPM and indexed settings reach the
[shared numeric decoder](../../mcu/apps/purifier/src/miio/numeric/mod.rs).
The [Factory adapter](../../mcu/apps/purifier/src/miio/factory.rs) supplies
a snapshot and submits accepted changes to the common control pass. A
missing or unreadable tag leaves wear unavailable, including after a
restart. An open door also prevents a reset from reaching the tag.

The [build script](../../mcu/apps/purifier/build.rs) selects the UART
adapter from the board routing and session contract before linking.
On AC-M6-B01, keeping both live implementations in the same async frame
exceeded the native slot by 7,804 bytes in a development build. The trial
checks the sessions separately, including the native CRC, the match
between ELF and transfer bytes, and observed replies in CortexSim.

The same trial removes the reader and exercises [sparse records](../../mcu/crates/purifier-storage/src/sparse.rs)
on the shared bus. Both the [asynchronous transport](../../mcu/apps/purifier/src/storage/sparse.rs)
and [polled transport](../../mcu/apps/purifier/src/runtime/cooperative/settings.rs)
use the same startup, preference and wear state machine. An unbound wear
counter can supply the unit only when no reader is fitted. The final variant
also removes the display attachment and its DMA interrupt.

The polled adapter has no chunked image reader. The full-image reader alone
would require the entire 8 KiB SRAM of an STM32F030 before reserving 228 B
for vectors, radio and the motor latch. Shorter prefix layouts would need
a polled implementation and a measured resource budget.
Synthetic identities stay outside the production and distribution lists.

## Physical inputs and independent checks

Both the motor interrupt and the register loop interpret a contact using
its [declared open level](../../mcu/boards/purifier/mod.rs). The buffered
[edge trigger](../../mcu/boards/purifier-boards/src/init.rs) and simulated
[switch](../../sim/cortexsim/assembly/mod.rs) consume that same level.
Changing one door input leaves the other lid, debounce times and restart
policy intact. The [reference pins](../../sim/cortexsim/wiring_reference.rs)
are recorded separately. They check the assembly before either side of a
factory UART comparison runs.

The [output trial](../../sim/cortexsim/output_trial.sh) builds four
synthetic controller images. It combines a fixed-pitch speaker with a held
GPIO, substitutes that speaker on TIM8 and TIM14, and exercises the
application update receiver without switched motor power. The timer type
determines which registers exist. The speaker circuit determines how to
start a note. Motor shutdown uses only the fitted supply lines.

## Adding a product

1. Place the specification under [products](../../mcu/products/). Reuse a
   physical assembly if all routes match. Add a new board only for a new
   physical configuration. Mark unconfirmed identifiers as unknown.
2. Select the motor, radio, controls, storage and loader independently.
   Consult the [purifier catalogue](../../mcu/products/purifier/catalogue.rs)
   for the typed application choices. Keep unqualified families on their
   [probe path](../simulation/README.md).
3. Add one row to the product registry. The [build adapter](../../mcu/xtask/src/board.rs)
   selects peripheral dependencies from the board routes. The loader
   determines reset options. The [application build](../../mcu/apps/purifier/build.rs)
   checks the bindings and applies the declared control schedule.
   Check the [build targets](../development/build-targets.md)
   and the [source map](../development/source-map.md) for consumers.
4. Supply independent fixtures and tests for the new selection. Check the
   linked image and resource margins before considering physical qualification.
   Build support and release eligibility are separate decisions.

The [component trial](../../sim/cortexsim/component_trial.sh) gives each
assembly a fresh build selector in an isolated source tree. It reuses the
component modules and the original radio identity. Only the new declaration
and a registry entry are needed. The trial inspects the ARM crate's compiler
inputs to catch a reference to a complete donor product. The host build
uses all registered products by design.

A second pass keeps the product identities and registers two synthetic
PCB revisions. One moves the rear button from PC12 to PC11. The other
swaps the 4 Lite key inputs on PB14 and PB15. Each revision has a
schematic, a [physical registry row](../../mcu/boards/purifier/mod.rs)
and a Cargo wiring feature. Each product points to its new board.
The trial checks the selected pins in the inspection report and builds
both Arm images. It does not assert that either board exists.

From the repository root, with the normal build dependencies cached, run
`sh sim/cortexsim/component_trial.sh /path/to/existing/scratch`. The
resulting test images stay outside the distribution catalogue.
