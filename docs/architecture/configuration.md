# Read a product declaration

From `mcu/`, run `cargo xtask inspect --product mb3`. This resolves the
commercial name, radio identity, board, clocks, buses and native image
layout. It also works for `ca4` and `za3` through `za5`, which describe
simulation probes. Only the eight purifier configurations have packable
applications.

```mermaid
flowchart TD
    Selector["Product selector"] --> Spec["Declaration in products/"]
    Spec --> Identity["Nameplate and radio name"]
    Spec --> PCB["Board and processor"]
    Spec --> Application["Application settings"]
    PCB --> Pins["Pins, fitted devices, oscillator"]
    Pins --> Constraints["Resolve shared resources"]
    Constraints --> Peripherals["HAL handles or direct I/O"]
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
| What is connected? | [Board](../../mcu/boards/purifier/ac_m6_b01.rs) lists devices. [Pin ownership](../../mcu/boards/purifier/ac_m6_b01/routing.rs) assigns signals to physical channels. |
| What is derived? | [Bus clocks](clock-tree.md) and [memory layout](memory-layout.md) are shared by the build and inspection tools. |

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
the selected layout defines them.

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
checks the four choices separately, including the native CRC, the match
between ELF and transfer bytes, and observed replies in CortexSim.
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
