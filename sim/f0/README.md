# Simulating an appliance on the F030

The [runner](scenarios/machine.rs) executes a freestanding ARMv6-M [probe](src/main.rs)
on the pinned CortexSim STM32F030C8 model. Each scenario exercises the application's
actual property handlers, UART parser, reply formatter and timers. It does not run
a vendor image. The choice of simulator does not identify a physical chip.

From the [MCU workspace](../../mcu/), with its pinned toolchain active, run

```sh
rustup target add thumbv6m-none-eabi
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test f0
```

The test builds the probe once and loads its ELF segments for each scenario.
There is no vector table in the ELF. The host supplies the initial SP, entry
point and a trap for every exception. There is no slot header, loader or
actuator driver. Never convert the probe to a device image.

## Where the simulation boundary lies

* [Clock and GPIO](src/registers.rs) select 48 MHz from HSI/2 × 12. The
  [radio](src/radio.rs) uses the profile's pins, alternate function and baud
  rate. The peer checks the resulting registers separately, since passing bytes
  through a simulated USART alone does not establish correct pin selection.
* The runner advances protocol time explicitly. Serial transmission takes
  simulated CPU cycles at the selected baud rate. The probe polls the UART.
  These tests do not establish DMA throughput, interrupt latency or electrical
  timing on a device.
* The first 256 bytes of SRAM belong to the runner. It supplies the board selector,
  elapsed clock and sample requests. The last 64 bytes of that region guard the
  downward stack. No initialized static data is needed. The linker enforces a
  56 KiB flash window above 0x08002000.
* A successful exchange requires the expected bytes, the probe's ready word,
  normal thread mode, the stack guard, expected clock enables and pin state, and
  no strict access errors. An injected undefined instruction separately verifies
  that reaching a cycle deadline cannot conceal a HardFault.

## Observations and assumptions

[Numeric and named transcripts](scenarios/main.rs) specify expected model,
MCU and BLE lines independently for each simulated reference revision.
[Session tests](scenarios/reports.rs) check coalesced changes, missing and late
acknowledgements, and observations that arrive while a report is in flight.
The simulation starts with power off. It uses project poll and reply intervals.
It does not reproduce every stock host query, retry period or autonomous restore.

* [CA4](scenarios/ca4.rs) receives raw SHT3x bytes and separate water, fault
  and speed observations. This covers both CRCs and the public getters.
  No electrical software I²C bus, unidentified accessory or HDC part is assumed.
* [ZA5](scenarios/climate.rs) uses the simulated I²C2 registers and an SHT3x
  peer on PB10/PB11. The synthetic bus runs at 100 kHz. A ready peer returns
  a complete frame immediately. A busy peer can refuse the read.
* [Fan settings](scenarios/fan.rs) cover the indicated reference revisions.
  The legacy fans do not attempt ZA5 climate acquisition.
* [Capacity cases](scenarios/capacity.rs) require every status to fit before
  a batch takes effect. No successful prefix may silently drop a trailing OFF.

Original firmware observations used to derive these cases are diagnostic.
A cold start with no previous clock setup reached an unsupported register before
UART on the fan images. CA4 required an initial GPIOC clock. In contrast, the
independent probe starts with reset peripherals and runs under strict checking.
Consult the [fan](../../mcu/apps/fan/README.md) and
[humidifier](../../mcu/apps/humidifier/README.md) notes for application limits.
