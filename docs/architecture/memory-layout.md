# Memory, startup and vectors

[Processor profiles](../../mcu/processors/lib.rs) name the SRAM bank used
by startup by its base address. The address must match a declared bank.
On STM32F030, it must also match the bank aliased at zero for remapped
vectors. [Loader contracts](../../mcu/loaders/purifier.rs)
validate the current native formats' program, staging and marker regions
against internal flash. Each region must fit in one bank. Distinct regions
can occupy separate banks. The native codec defines the installed and
file-backed extents, while the processor and startup define where code runs
and where the stack and retained records live.

The [layout resolver](../../mcu/products/purifier/memory.rs) allocates only
the SRAM requested by each owner. Main-memory views can start at different
bank bases. Processor relocation requirements select the bank and size of
the vector copy. Motor safety reserves an aligned warm-reset latch in
startup SRAM. Radio DMA requests an aligned ring, with startup SRAM as
the default. A separate DMA-accessible bank can be selected in the layout
resolver, leaving the startup bank unchanged. The production purifier linker
currently requires every radio reservation in startup SRAM. The loader's
called-entry ABI reserves 16 bytes above the stack with an aligned
initial stack pointer. The board independently selects SRAM or backup
registers for the buffered application’s motor and fault history. SRAM
history shares the reserved area when the called ABI exists.

The [address range operations](../../mcu/processors/memory.rs) reserve from
either end of the selected bank and reject allocations that exceed its span.
The remaining space in startup SRAM holds linked data and the stack. The
board independently describes which electrical reset events invalidate saved
history.

[The linker adapter](../../mcu/apps/purifier/build/linker.rs) writes the
selected fragments in Cargo's build directory. The [purifier build adapter](../../mcu/xtask/src/purifier.rs)
applies its product, handoff and motor stop checks using the resolved
addresses. The [common ELF checks](../../mcu/xtask/src/elf.rs) measure flash
and validate Cortex-M vector placement. The simulator has its own expectations.
The purifier adapter uses the shared [ELF load data reader](../../mcu/xtask/src/pack.rs)
to assemble the flat program span required by its native formats. Transport
prefixes and distribution metadata do not change executable addresses.

```mermaid
flowchart TD
    Banks["Processor memory banks and startup SRAM base"] --> Resolve["MemoryLayout::resolve"]
    Boot["Loader regions and image format"] --> Resolve
    Reserve["Vector copy, radio DMA, motor latch, boot record"] --> Resolve
    Resolve --> Link["Generate memory.x and startup fragments"]
    Resolve --> Audit["Validate ELF placement and entry"]
    Link --> ELF["Firmware ELF"]
    ELF --> Audit
    Audit --> File["Pack native transfer"]
    File --> Start{"Entry mechanism"}
    Start --> Call["Called reset<br/>early vectors, then runtime VTOR"]
    Start --> Reset["Reset entry<br/>SP and VTOR"]
    Start --> Remap["Observed application entry<br/>copy vectors and remap SRAM"]
```

| Profile | Native startup requirements |
| --- | --- |
| [3H](../../mcu/products/purifier/mb3/mod.rs) | 512 KiB flash, 256 KiB SRAM. Primary slot begins at `0x0800C000` and spans 208 KiB. The native 512-byte header precedes the early vectors at `0x0800C200`. Runtime vectors start at `0x0800C400`. Staging begins at `0x08040000`. The top 16 bytes of SRAM carry startup history. |
| Elite, 4, 4 Pro and Smartmi | Product-specific [transfer and application boundaries](../firmware/image-formats.md). The startup stub sets the stack and interrupt table. Backup registers hold restart history. |
| Both 3C revisions and 4 Lite | 8 KiB SRAM includes 192 bytes of remapped vectors, 32 bytes of radio RX storage and a 4-byte motor latch. At most 7,964 bytes remain for linked data and stack together. The observed 56,322-byte transfer contains at most 56,316 executable bytes. Its end proves no additional free partition. |

## Simulation probe

For the supported fan and humidifier specifications, the
[build adapter](../../mcu/xtask/src/recipe.rs) can build and inspect the
[shared CortexSim probe](../../sim/cortexsim/firmware/fan_humidifier/README.md).
From `mcu/`, run `cargo xtask build --product za3` or
`cargo xtask size --product ca4`. These commands return a simulation ELF.
They check the probe's load extent, entries, and lack of initialized
storage using the same ELF tools as the purifier build. CortexSim supplies
the vectors and chooses the appliance through the probe's mailbox. Native
pack, verification and signing require a native firmware contract.

## Inspect an actual build

From `mcu/` run `cargo xtask build --board mb3` and supply the printed ELF
path to `cargo xtask inspect --product mb3 --elf <path>`. The tool checks
the product marker, vector placement, entry point and occupied regions.
Linked span includes alignment gaps. Individual symbol sizes after LTO can
omit inlined code and overlap with other symbols. Do not sum those rows to
estimate module budgets.

A linker can bound capacity but cannot measure maximum runtime use.
`--observed-stack-bytes` accepts a measured sample for that ELF. The
[simultaneous load test](execution.md#what-fits-in-8-kib) exercises radio,
control and storage under load. Untouched bytes describe that run only.
See [loader handoff](../firmware/handoff.md) and
[package verification](../firmware/signing.md) for what crosses each boundary.
