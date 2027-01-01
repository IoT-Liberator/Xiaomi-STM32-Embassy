# From appliance to firmware

Open a [product](../products/README.md) to see what the appliance can do.
Follow its board for the fitted parts and the processor for limits. For a
worked example start with the [Mi Air Purifier 3H](../../mcu/products/purifier/mb3/mod.rs),
open [AC-M6-B01](../../mcu/boards/purifier/ac_m6_b01.rs) and then
[STM32F412](../../mcu/processors/stm32f412/mod.rs).

```mermaid
flowchart TD
    Product["Product<br/>Identity and capabilities"]
    Product --> Board["Board"]
    Product --> App["Application"]
    Product --> Loader["Loader contract"]
    Product --> Radio["Radio protocol"]
    Board --> CPU["Processor"]
    Board --> Parts["Physical buses, pins and devices"]
    Drivers["Component limits"] --> Clocks
    Radio --> Clocks
    Parts --> Sim
    App --> Rules["Control and safety"]
    App --> IO["Scheduling and presentation"]
    CPU --> Clocks["Clocks and buses"]
    Parts --> Clocks
    CPU --> Memory["Memory layout"]
    Loader --> Memory
    Clocks & Memory & IO & Rules & Radio --> Build["Linked firmware"]
    Build --> Native["Native transfer"]
    Native --> Sim["CortexSim"]
    Native --> Package["Signed distribution<br/>qualified products only"]
    classDef source fill:#d5f3ed,stroke:#167366,color:#103a35
    classDef derived fill:#e9eaff,stroke:#555ea1,color:#242951
    class Product,Board,Loader,CPU,Parts source
    class Clocks,Memory,Build,Native derived
```

| To understand | Follow |
| --- | --- |
| What defines one model | [Product, board and processor](configuration.md) |
| The effective speed of a display or sensor | [Clock tree and buses](clock-tree.md) |
| Where execution starts and what survives a reset | [Memory layout](memory-layout.md) |
| How user input and measurements affect the motor | [Control and scheduling](execution.md) |
| Which bytes reach the controller | [Native and signed images](../firmware/image-formats.md#signed-files) |

## Where responsibilities meet

```mermaid
flowchart TB
    subgraph Appliance
        P["Product"] --> A["Application"]
        P --> R["Protocol"]
        P --> E["Execution"]
    end
    subgraph Hardware
        CPU["Processor"] --> PCB["Board"]
        Components["Components"] --> PCB
    end
    subgraph Platform
        Drivers["Drivers"] --> Clock["Clock resolver"]
        L["Loader"] --> M["Memory resolver"]
    end
    PCB --> P
    L --> P
    PCB --> Clock
    CPU --> M
    A & R & E & M & Clock --> F["Firmware"]
    F --> N["Native image"]
    N --> Sim["Simulation"]
    N --> D["Distribution"]
```

The [fan](../../mcu/products/fan/mod.rs) and
[humidifier](../../mcu/products/humidifier/mod.rs) have typed probe
specifications. Those declarations stop before installation. They can
exercise protocols and peripherals without asserting a loader layout.
The [evidence table](../validation/units.md) records physical purifier
runs separately from simulator results.
