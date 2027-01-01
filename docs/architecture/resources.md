# Peripheral resource plan

Read the [3H schematic](../../mcu/boards/purifier/ac_m6_b01.rs) or the
[4 Lite schematic](../../mcu/boards/purifier/rmb1_board.rs) to find what is
physically connected. The [product composer](../../mcu/products/purifier/resources.rs)
builds one static plan for that assembly using the
[processor resource resolver](../../mcu/processors/resources/mod.rs).
The [buffered adapter](../../mcu/boards/purifier-boards/src/board/pinout.rs)
binds typed HAL handles to the plan. The
[cooperative adapter](../../mcu/apps/purifier/src/runtime/segments/registers.rs)
uses the [resolved register settings](../../mcu/products/purifier/segment_resources.rs)
directly.

```mermaid
flowchart LR
    PCB["Board schematic<br/>Pins, devices, required routes"]
    Product["Product<br/>Application and protocol requirements"]
    Silicon["Processor<br/>Legal connections and interrupt groups"]
    Limits["Clock tree and component limits"]
    Compose["Product::resolve_resources"]
    Plan["One checked resource plan"]
    PCB --> Compose
    Product --> Compose
    Silicon --> Compose
    Limits --> Compose
    Compose --> Plan
    Plan --> HAL["Buffered HAL bindings"]
    Plan --> Registers["Cooperative register settings"]
    Plan --> Inspect["xtask inspect"]
    PCB --> Virtual["CortexSim device topology"]
    Fixture["Independent wiring and register expectations"] --> Test["CortexSim checks"]
    Virtual --> Test
    HAL --> ELF["Linked firmware"]
    Registers --> ELF
    ELF --> Test
```

## Owners, electrical functions and bindings

The owner identifies a component or an assembly of pins. The electrical
function describes what its connection does in the selected plan. The binding
identifies the concrete peripheral, pin function, interrupt or DMA lane the
adapter uses to implement that connection. A single owner can require more
than one connection.

The resolver checks all claims together, including conflicting uses made by
the same owner. Compatible channels can share a PWM counter when their
prescaler and reload agree. EXTI lines can share a grouped vector when their
requirements agree. Each peripheral and GPIO is claimed once. The allocator
keeps required routes with `Selection::On`, tries a preference first with
`Selection::Prefer` and uses the first legal available route with
`Selection::Any`. A conflicting claim reports the resource and its prior
owner. The [resolver tests](../../mcu/processors/resources/tests.rs) check
both independent plans and conflicting simultaneous claims.

The processor's [RCC routes](../../mcu/processors/resources/routes.rs)
reserve both crystal pads when the board selects an external oscillator.
The [Mi Air Purifier 3H](../../mcu/boards/purifier/ac_m6_b01.rs) uses
PH0 and PH1. The [Xiaomi Smart Air Purifier 4](../../mcu/boards/purifier/mb5_board.rs)
uses PD0 and PD1 on its F103-compatible peripheral map. These routes follow
the inferred 16 MHz crystal configurations. An internal clock leaves the
pair unclaimed.
Boards declare preserved debug signals separately. The five buffered
assemblies retain PA13 and PA14 for SWD. Only the 3H reserves PB3 for
the J9 trace connection. The [Elite](../../mcu/boards/purifier/meb1_board.rs)
uses PB3 for the UV lamp.

Firmware resolves the selected product at build time and uses the result at
initialization. An alternative set of connections can be tested by resolving
it independently with the permanent claims. Version 0.9.5 has a single active
plan and exclusive handles throughout execution. Driving PA15 low during
particle recovery changes the level of an already owned GPIO.

## Inspect the plan

From `mcu/`, run either example.

```sh
cargo xtask inspect --product mb3 --explain
cargo xtask inspect --product rmb1 --explain
```

On 3H, the motor waveform uses PA1 on TIM5 channel 2. TIM4 TRGO feeds
TIM5 ITR2 to cut off the waveform independently of interrupt service.
TIM4 uses priority P0. The regular 5 ms motor tick dispatches through SDIO
at P5, and SPI4 runs the motor executor at P6. These two vectors bind
software tasks. USART1, USART6 and the dedicated touch input use P7.
The resolver maps PC7 to EXTI7 and its grouped `EXTI9_5` vector. PWM
indicators start at zero compare before their pins switch to the timer
function. See [control and safety](execution.md) for the application path.

On 4 Lite, the motor waveform uses PA4 on TIM14 channel 1. The
cooperative loop samples feedback and contacts and uses TIM6 as its
millisecond clock. SysTick enforces the 20 ms cutoff and IWDG provides
independent reset. The radio receive ring uses polled DMA while external
interrupts remain masked.

Inspect reports the actual routes, divisors and resource constraints. Add a
matching `--elf` to see linked flash and RAM usage. The
[build targets guide](../development/build-targets.md#inspect-a-declaration)
describes the stack measurement option and the limits of fan and humidifier
probe profiles.
