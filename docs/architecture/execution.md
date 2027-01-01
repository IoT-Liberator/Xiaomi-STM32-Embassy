# How a purifier decides what to do

A radio command can ask for more air. A contact opening during the same
pass can still stop the motor. To trace that decision, start at
[`pass::run`](../../mcu/crates/purifier-runtime/src/pass.rs). All seven purifiers
use it, including both revisions of the 3C.

```mermaid
flowchart TB
    profile(["Profile and inputs<br/>Hardware · calibration<br/>Host · keys · sensors"])
    subgraph ports["Execution adapters"]
        buffered["BufferedPass<br/>Embassy tasks"]
        polled["PolledPass<br/>Polling loop"]
    end
    subgraph policy["One control pass"]
        order["pass::run<br/>Restore · contacts · host<br/>Sensors · contacts · keys"]
        demand["Cycle::step<br/>Mode · Auto · ramp"]
        order --> demand
    end
    subgraph protection["Drive authority"]
        drive["MotorLoop::drive<br/>Interlocks · feedback"]
        timer["Board driver<br/>Timer &amp; motor supply"]
        drive --> timer
        stop["Independent cutoff<br/>Deadline · watchdog"]
        stop -.-> timer
    end
    publish["Effects<br/>Panel · reports · storage"]
    profile --> buffered
    profile --> polled
    buffered --> order
    polled --> order
    demand -->|Requested RPM| drive
    demand --> publish
    classDef source fill:#e7f2fe,stroke:#5483bf,color:#12365e
    classDef adapter fill:#f4f1ff,stroke:#8d76c6,color:#35226a
    classDef control fill:#ddf6f1,stroke:#23877a,color:#0b453e
    classDef guard fill:#fff1df,stroke:#c9873a,color:#66360a
    class profile,publish source
    class buffered,polled adapter
    class order,demand control
    class drive,timer,stop guard
    style ports fill:#f9f8ff,stroke:#ac9dd2,color:#433475
    style policy fill:#f3fcfa,stroke:#65aea4,color:#0c5248
    style protection fill:#fffbf6,stroke:#d9a361,color:#77481a
```

## One pass, in order

1. **Restore.** Merge verified preferences with the commands already accepted
   since boot. A repeated default counts as an explicit choice. An early
   brightness change leaves the other preferences eligible for restoration.
   The [EEPROM layout](../apps/purifier/eeprom-layout.md) determines the read extent and the
   fields that must stay together.
2. **Listen.** Sample open contacts before accepting host input. Consume
   available sensor observations with their acquisition timestamps.
   [Particle publication](../../mcu/crates/purifier-runtime/src/buffered.rs)
   replaces unavailable channels and preserves a measured zero.
3. **Resolve input.** Sample contacts again and combine both masks. A brief
   opening wins for the entire pass. The local operator sees the effect of
   any host command accepted in this pass. [Panel actions](../apps/purifier/controls.md)
   respect the current lock, door and update state.
4. **Decide.** [`Cycle::step`](../../mcu/crates/purifier-runtime/src/cycle.rs)
   resolves source expiry and inhibits. In Auto,
   [`CurveRun`](../../mcu/crates/purifier-runtime/src/curve_run.rs) compares
   eligible demands in RPM before applying the ramp. A held report cannot
   renew the reading for Auto. The [local sensor and effective air](../protocols/service-91/external-air.md)
   remain separate, so two cooperating purifiers cannot sustain a maximum
   by reporting it back to each other.
5. **Publish the request.** [`MotorLoop::drive`](../../mcu/crates/purifier-core/src/motor.rs)
   checks feedback and interlocks. On buffered boards the motor interrupt
   consumes the request independently. Control charges the drive reported
   by that interrupt. On polled boards the supervisor runs inside the pass.
   It supplies the permitted drive to [`WearClock::charge`](../../mcu/crates/purifier-core/src/filter.rs)
   and the foreground loop writes the timer immediately after the pass.
   The [filter account](../apps/purifier/filter-life.md) uses local pollution to weight each
   completed second. Each transport publishes its own units and report groups.

The two storage codecs supply different restore inputs. The
[image adapter](../../mcu/apps/purifier/src/storage/settings.rs) merges typed
settings with `Controller::restore_untouched`. The [record adapter](../../mcu/apps/purifier/src/runtime/cooperative/settings.rs)
checks the same field ownership before applying validated numeric values
and synchronizing the confirmed report state. The [product storage profile](../../mcu/products/purifier/storage.rs)
selects the byte layout independently of the radio address map.
[Decoded preferences](../../mcu/apps/purifier/src/numeric/preferences.rs)
reach the same validation through either input. The [restore tests](../../mcu/apps/purifier/tests/segmented/restore.rs)
check that every value in the supported records passes numeric validation.

The [image codec](../../mcu/crates/purifier-storage/src/layout/settings.rs)
identifies auxiliary settings such as gesture, ionizer, plasma and UV.
The [settings owner](../../mcu/apps/purifier/src/storage/settings.rs)
restores these and any gas history before their first input poll. A
controller-only map can process commands during the read because each
controller field records whether an accepted command already owns it.
Image length controls I/O only. The [capability test](../../mcu/apps/purifier/tests/capabilities.rs)
combines an Elite settings image, Smartmi panel art, a 3H drive and an H44
input without registering a new product.

Both adapters hold the motor off while starting up. An accepted power
request can change the live settings while EEPROM reads are pending.
Drive waits until the restore has finished or storage has reported its
terminal failure. This keeps the motor from starting on a default speed
just before a saved mode or Favorite takes effect. A failed read leaves
the accepted changes and safe defaults in force. The segmented protocol
has no MCU firmware-transfer receiver, so it has no update hold.

The [adapter parity tests](../../mcu/apps/purifier/src/polling/tests.rs)
drive both application entry points with the same speed table, settings
and timestamped frames. They check the commanded RPM through an Auto ramp,
stall retry backoff, contact opening and the shared startup interlock. The buffered adapter samples the interrupt supervisor's
levels and sticky edges. The foreground adapter consumes the last motor
decision and samples contact twice per pass. The independent motor path
still decides whether the requested RPM can reach the timer.

The [ordering tests](../../mcu/crates/purifier-runtime/tests/pass.rs) exercise
a contact transition between samples. The [motor deadline](../apps/purifier/motor-supervision.md)
also works when the application cannot finish the pass.

## Who owns the state?

| State | Owner | Boundary |
| --- | --- | --- |
| Requests and preferences | [`Appliance`](../../mcu/apps/purifier/src/lib.rs) and its [`Controller`](../../mcu/crates/purifier-core/src/controller.rs) | Drivers return observations. The controller accepts or refuses changes. |
| Particle stream | [Sensor driver](../../mcu/crates/drivers/pms/src/driver.rs) | One UART owner supplies bytes. The installed sensor determines which measurements are available. |
| Auto history | [`Cycle`](../../mcu/crates/purifier-runtime/src/cycle.rs) | The radio can stage a settings transaction without cloning the curve history or external sources. |
| Drive and latch | [Motor supervisor](../../mcu/crates/purifier-core/src/motor.rs) | The [board driver](../drivers/motors/contacts-and-feedback.md) converts the permitted RPM to timer ticks. Contact and deadline protection can revoke drive. |
| Filter identity and wear | [Filter accounting](../../mcu/apps/purifier/src/filter/mod.rs) and [shared counter](../../mcu/crates/purifier-core/src/filter.rs) | A matching tag keeps the higher count unless an explicit adjustment targets the current tag. The [record codec](../../mcu/crates/purifier-storage/src/sparse/filter.rs) stores wear independently on boards without a reader. |
| Presentation | [Panel coordinator](../../mcu/apps/purifier/src/ui/panel.rs) or [segment state](../../mcu/apps/purifier/src/numeric.rs) | Transfers consume the latest picture. Slow displays cannot own gesture timing. |

### What can vary independently?

- [Clock rates](../../mcu/boards/purifier-boards/src/clocks/timing.rs) describe the
  processor and peripheral buses. The [motor profile](../../mcu/products/purifier/motor.rs)
  declares the drive requirements. The [resource plan](../../mcu/products/purifier/resources/motor.rs)
  derives the timer conversion from those requirements and the timer clock.
  Auto compares speeds in RPM even when a timer can only produce a whole
  number of pulses per second.
- [Service 91](../protocols/service-91/README.md) reports nominal target and ramp RPM at
  `91:30` without a binding. During cooperation, `91:56` explains which source
  requested ventilation before ramping. Neither field measures rotor speed.
- The [installed image](../../mcu/boards/purifier-boards/src/boot/identity.rs) supplies
  length and CRC for `91:4`. The [running program](../../mcu/crates/link-service/src/firmware_version.rs)
  supplies `91:5`. Changing the retained fault store cannot select a loader,
  change the application version or move the vectors.
- [Fitted sensors](../../mcu/products/purifier/sensors.rs) determine which
  buses to probe. A validated particle frame determines available readings.
  Changing the displayed artwork cannot enable a treatment output.

## Two ways to visit the hardware

```mermaid
flowchart LR
    subgraph Tasks["Asynchronous tasks"]
        Inputs["Key, sensor and storage tasks"] --> Mail["Timestamped events"]
        Mail --> Buffered["BufferedPass"]
    end
    subgraph Loop["Cooperative execution"]
        IO["Bounded peripheral visits"] --> Polled["PolledPass"]
    end
    Buffered & Polled --> Pass["pass::run"]
    Pass --> Cycle["Cycle::step"]
    Cycle --> Intent["Demand and visible effects"]
    Intent --> Screen["Display task"]
    Intent --> Digits["Segment I/O"]
```

The board supplies the I/O adapter. Both adapters apply the
[static resource plan](resources.md) before the product starts its control
schedule. On a buffered board the production schedule waits for an input
event or the next deadline, with a five millisecond ceiling. The
[configuration trial](../../sim/cortexsim/configuration_trial.sh) changes
only that schedule to cooperative polling at 56 MHz. It samples the same
queues once per millisecond or at an earlier deadline. Peripheral tasks,
the interrupt-driven motor, timer gate and display transport keep their
owners. Register-only boards poll their peripherals directly. Their
[bindings](../../mcu/products/purifier/catalogue.rs) reject an event-driven
schedule at build time because the required wake interrupts are unavailable.

**Buffered I/O.** [Startup](../../mcu/apps/purifier/src/runtime/ports.rs)
calls [board preparation](../../mcu/boards/purifier-boards/src/boot/identity.rs)
with interrupts masked, distributes the peripherals and installs the motor
deadline handler. It then unmasks interrupts before awaiting storage I/O.
[`BufferedPass`](../../mcu/apps/purifier/src/runtime/control.rs) consumes
timestamped input from Embassy workers. The [keys](../../mcu/apps/purifier/src/ui/keys.rs)
feed [gesture recognition](../../mcu/crates/ui/src/keys/panel.rs) and
[effects](../../mcu/apps/purifier/src/ui/effects.rs). A separate
[display task](../../mcu/apps/purifier/src/ui/display.rs) owns the framebuffer
and can retry a failed transfer. [Screen](../../mcu/crates/ui/src/panel/screen.rs)
paces repeated boot frames to leave time for verified storage reads.
The [motor interrupt](../../mcu/apps/purifier/src/motor/interrupt.rs) reads an atomic
[request](../../mcu/crates/purifier-runtime/src/motor.rs) every 5 ms.

**Polled I/O.** [`PolledPass`](../../mcu/apps/purifier/src/runtime/cooperative/mod.rs)
visits each peripheral without waiting for a full transfer.
[Numeric](../../mcu/apps/purifier/src/numeric.rs) holds the state that can change
in a transactional SET. [Polling](../../mcu/apps/purifier/src/polling/mod.rs)
keeps the motor supervisor, particle driver and control history outside those
copies. The [radio](../../mcu/apps/purifier/src/runtime/cooperative/radio.rs)
borrows a pending frame. A [SysTick deadline](../../mcu/apps/purifier/src/runtime/cooperative/boot.rs)
stops the motor if the foreground pass stalls.

## Motor safety

```mermaid
flowchart TB
    Request["Mode, sensors and limits"] --> RPM["Nominal demand in RPM"]
    RPM --> Drive["Motor loop"]
    Feedback["Tachometer feedback"] --> Drive
    Drive --> Gate{"Drive permitted?"}
    Gate -->|Yes| PWM["Apply timer command"]
    Gate -->|No| Stop["Inhibit motor output"]
    Contact["Open interlock"] --> Stop
    Deadline["Missed hardware deadline"] --> Stop
    Stop --> Fault["Preserve first cause when applicable"]
    Fault --> Recovery["Qualified restart or reset"]
    Watchdog["Independent watchdog"] --> Recovery
```

The timing path runs independently of display and radio transfers. The
[peripheral bindings](resources.md#inspect-the-plan) keep the buffered
timer gate and the cooperative SysTick cutoff tied to their validated routes.
[Motor supervision](../apps/purifier/motor-supervision.md) defines the contact and
feedback rules. [Deadline tests](../apps/purifier/motor-deadlines.md) cover
foreground stalls and interrupt handling.

## What fits in 8 KiB?

On the STM32F030 target, `size_of::<HostLink>()` is 9,544 bytes before a
stack or display. It cannot fit in 8,192 bytes of SRAM. The [linker](../../mcu/apps/purifier/segments.x)
reserves 192 bytes for vectors, 32 for radio DMA and four for the motor
latch. The numeric appliance, reports and link occupy 1,928 bytes.
`Polling` adds 1,576 bytes including three source slots. These live objects
already contribute to the stack measurements below. A 128 × 96 framebuffer
at four bits per pixel alone would take another 6,144 bytes.

A controlled comparison used Rust 1.99.1, the release profile, identical
firmware sources and an empty build identifier in both copies. The only
change in the second copy was a call to `self.io.demand.invalidate()`
immediately before [`Cycle::step`](../../mcu/apps/purifier/src/polling/mod.rs).
It forces a fresh calculation between individual UART bytes. Normal operation
reuses Auto demand until a relevant change, source expiry or curve deadline.
A stop or inhibit always takes precedence.

| Board | Auto demand | Flash of 56,316 B | Static RAM | Stack written / untouched | Drive cutoff | GET values |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 3C mb4 | Reuse | 53,284 B | 228 B | 7,504 / 460 B | 1,415 µs | 32/32 |
| 3C mb4 | Recompute | 53,236 B | 228 B | 7,504 / 460 B¹ | 55 µs | 0/32 |
| 3C mb4a | Reuse | 53,356 B | 228 B | 7,496 / 468 B | 1,388 µs | 32/32 |
| 3C mb4a | Recompute | 53,308 B | 228 B | 7,496 / 468 B¹ | 114 µs | 0/32 |
| 4 Lite rmb1 | Reuse | 54,848 B | 228 B | 7,344 / 620 B | 1,395 µs | 32/32 |
| 4 Lite rmb1 | Recompute | 54,800 B | 228 B | 7,352 / 612 B¹ | 72 µs | 0/32 |

¹ [Capacity under load](../../sim/cortexsim/tests/segmented/air.rs) fills all
three source slots and exercises curve writes, range discovery, a 32-property
SET and an open contact. Recomputing lost the reply to `91:31` on all
three boards. The instrumented run measured the stack only up to that timeout.
The successful runs checked all 48 vector words and the motor latch.

The separate [UART flood test](../../sim/cortexsim/tests/segmented/motor.rs)
injects particles every 40 ms, queues a 32-property GET and opens the guard
for 2 ms. The normal builds returned all 32 values in 60 ms.
Recomputing saved 48 flash bytes per board. The DMA receiver restarted once and
lost the GET. The shorter cutoff times therefore reflect different completed
work. Each time measures one simulated opening to drive cutoff. Rotor coast,
worst-case interrupt nesting and physical timing require separate evidence.
Stack paint shows the deepest observed write. Recheck it on each linked image.

### Reproduce the comparison

Use two source copies of `6fd4be96d8749ca448b0fef882e4239d08cc4276`
outside a Git checkout. Apply the single invalidation above in the second
copy. In each, run from `mcu/` with the locked dependencies. The release
profile uses size optimization, fat LTO, one codegen unit and overflow
checks on `thumbv6m-none-eabi`.

```sh
export XTASK_LOCKED=1
for board in mb4 mb4a rmb1; do
    cargo xtask pack --board "$board"
    cargo xtask size --board "$board"
done
```

Use the test harness from the unmodified copy for both runs. Set
`HARNESS_ROOT` to that copy's absolute path. Its [flood test](../../sim/cortexsim/tests/segmented/motor.rs)
requires all 32 GET values in addition to the contact cutoff.

```sh
export PEMU_MB4_PACK="$PWD/target/pack/mb4.bin"
export PEMU_MB4A_PACK="$PWD/target/pack/mb4a.bin"
export PEMU_RMB1_PACK="$PWD/target/pack/rmb1.bin"
cargo test --locked --release --manifest-path "$HARNESS_ROOT/sim/cortexsim/Cargo.toml" \
    --test segmented -- --nocapture air::capacity_under_load:: motor::contact_during_uart_flood::
```

The forced-recalculation run should fail on all three profiles.
A failed capacity run exits before the normal
stack report. The partial observations above required reading the same
painted words at the failed request.

## Adding a board

Start with the [product registry](../../mcu/products/purifier/registry.rs),
[board wiring](../../mcu/boards/purifier/) and [profiles](../apps/purifier/README.md).
Specify the actual pins, motor calibration, contact policy, storage layout,
display controller and wire contract. Reuse an existing adapter when the I/O
fits. A new peripheral needs a driver and independent [simulation evidence](../simulation/README.md).
Follow the [integration checklist](../development/source-map.md#adding-a-purifier) for build,
regression and comparison coverage.
