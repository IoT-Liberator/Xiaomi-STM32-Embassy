# From appliance to firmware

Open a [product](../products/README.md) to see what the appliance can do.
Follow its board for the fitted parts and the processor for limits. For a
worked example start with the [Mi Air Purifier 3H](../../mcu/products/purifier/mb3/mod.rs),
open [AC-M6-B01](../../mcu/boards/purifier/ac_m6_b01.rs) and then
[STM32F412](../../mcu/processors/stm32f412/mod.rs).

```mermaid
flowchart TD
    Product["Product<br/>Identity and capabilities"]
    Product --> Board["Board schematic"]
    Product --> App["Application and execution"]
    Product --> Loader["Loader contract"]
    Product --> Radio["Radio protocol"]
    Board --> CPU["Processor"]
    Board --> Parts["Physical buses, pins and attachments"]
    CPU --> Clocks["Clocks and bus timing"]
    Drivers["Component limits"] --> Clocks
    Radio --> Clocks
    Parts --> Clocks
    Clocks & CPU & Parts & App --> Resources["Static resource plan"]
    CPU & Loader --> Memory["Memory layout"]
    Resources --> Adapters["Buffered HAL or cooperative registers"]
    Resources --> Inspect["xtask inspect"]
    Memory & Adapters & App & Radio --> Build["Linked firmware"]
    Build --> Native["Native transfer"]
    Parts --> Sim["CortexSim assembly"]
    Native --> Sim
    Native --> Package["Signed distribution<br/>qualified products only"]
    classDef source fill:#d5f3ed,stroke:#167366,color:#103a35
    classDef derived fill:#e9eaff,stroke:#555ea1,color:#242951
    class Product,Board,Loader,CPU,Parts source
    class Clocks,Resources,Memory,Build,Native derived
```

| To understand | Follow |
| --- | --- |
| What defines one model | [Product, board and processor](configuration.md) |
| The effective speed of a display or sensor | [Clock tree and buses](clock-tree.md) |
| Which pins, timers, DMA lanes and interrupts are assigned | [Peripheral resource plan](resources.md) |
| Where execution starts and what survives a reset | [Memory layout](memory-layout.md) |
| How user input and measurements affect the motor | [Control and scheduling](execution.md) |
| Which bytes reach the controller | [Native and signed images](../firmware/image-formats.md#signed-files) |

The [fan](../../mcu/products/fan/mod.rs) and
[humidifier](../../mcu/products/humidifier/mod.rs) have typed probe
specifications. Those declarations stop before installation. They can
exercise protocols and peripherals without asserting a loader layout.
The [evidence table](../validation/units.md) records physical purifier
runs separately from simulator results.
