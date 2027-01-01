# Peripheral resource plan

Read the [3H schematic](../../mcu/boards/purifier/ac_m6_b01.rs) or the
[4 Lite schematic](../../mcu/boards/purifier/rmb1_board.rs) to find what is
physically connected. The [product composer](../../mcu/products/purifier/resources.rs)
builds one static plan for that assembly using the
[processor resource resolver](../../mcu/processors/resources/mod.rs).
The [buffered adapter](../../mcu/boards/purifier-boards/src/board/pinout.rs)
binds typed HAL handles to the plan. The
[cooperative adapter](../../mcu/apps/purifier/src/runtime/cooperative/registers.rs)
uses the [resolved register settings](../../mcu/products/purifier/segment_resources.rs)
directly. The [radio buffer measurements](radio-buffers.md) explain the
transport budget for each direction.

One [board declaration](../../mcu/boards/board.rs) describes an assembly or
a set of revisions sharing the same wiring. A touch interrupt belongs with
its controller on the I²C bus. The particle control pad states when it can
change level and how long recovery must hold it low. At millisecond precision
the driver adds one tick to guarantee that minimum. Indicator groups specify
a carrier and counter resolution once. The timer channels name their physical
roles, which select [brightness fields](../../mcu/boards/purifier/indicators.rs).
Inactive channels still reserve their pads.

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

## Motor command timing

A product declares the drive period, feedback rate and minimum start
interval in its [motor profile](../../mcu/products/purifier/motor.rs).
The [resource plan](../../mcu/products/purifier/resources/motor.rs) binds
that request to the clock of the installed timer. The [runtime converter](../../mcu/crates/purifier-core/src/fan.rs)
calculates reload and compare values for each RPM request.

The Elite divides directly in RPM. The 4 truncates to whole hertz before
division. Both use a 1 MHz counter. The 4 Pro and Smartmi also truncate
but use a nominal 125 kHz and one extra timer input clock per count.
With 72 and 120 MHz inputs this gives PSC 576 and 960 respectively.
[Swapping only the drive](../../mcu/products/purifier/tests/motor_supply.rs)
keeps the installed clock and supply. The unprescaled and cooperative
pulse outputs keep their own timer widths and safety routes.

## Inspect the plan

From `mcu/`, run either example.

```sh
cargo xtask inspect --product mb3 --explain
cargo xtask inspect --product rmb1 --explain
```

The [gated motor driver](../../mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs)
keeps the PWM channel disabled during setup. The HAL needs a nonzero rate
to initialize its 16-bit period. The driver derives it from the timer clock.
The first allowed RPM sets the prescaler, reload and compare registers.
An update event latches all three before the channel can drive the pin.
The [startup test](../../sim/cortexsim/tests/startup/resource_registers.rs)
observes these writes and the simulated fan across a fault and reset.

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
