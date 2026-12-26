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
The [reset harness](BOOT.md) supplies a synthetic handoff and two vector
tables. Neither table nor the handoff is in the ELF. There is no slot header,
device loader or actuator driver. Never convert the probe to a device image.

## Where the simulation boundary lies

* [Clock and GPIO](src/registers.rs) select 48 MHz from HSI/2 × 12. The
  [radio](src/radio.rs) uses the profile's pins, alternate function and baud
  rate. The peer checks the resulting registers separately, since passing bytes
  through a simulated USART alone does not establish correct pin selection.
* The runner advances protocol time explicitly. Serial transmission takes
  simulated CPU cycles at the selected baud rate. The probe polls the UART.
  These tests do not establish DMA throughput, interrupt latency or electrical
  timing on a device.
* The first 256 SRAM bytes hold 48 vectors and retained reset notes. The
  runner's mailbox occupies 0x20000100–0x200001BF, followed by a 64-byte
  guard and a painted 7,680-byte stack. The linker places code and constants
  at 0x08002100–0x0800FFFF. No initialized static data is needed.
* A successful exchange requires the expected bytes, the probe's ready word,
  normal thread mode, the stack guard, expected clock enables and pin state, and
  no strict access errors. An injected undefined instruction separately verifies
  that reaching a cycle deadline cannot conceal a HardFault.

## Observations and assumptions

[Numeric and named transcripts](comparison/scenarios.rs) specify expected model,
MCU and BLE lines independently for each simulated reference revision.
[Session tests](scenarios/reports.rs) check coalesced changes, missing and late
acknowledgements, repeated losses of a correction back to the original value,
and observations that disappear or change while a report is in flight.
The simulation starts with power off. It uses project poll and reply intervals.
It does not reproduce every stock host query, retry period or autonomous restore.

* [CA4](scenarios/ca4.rs) receives raw SHT3x bytes and separate water, fault
  and speed observations. The optional [software I²C peer](scenarios/ca4_bus.rs)
  checks GPIO edges on PB10/PB11, address and command ACKs, both CRCs and
  recovery. It assumes ideal pull-ups and immediate data. Clock stretching,
  conversion time, other accessories and the HDC device remain unverified.
* [ZA5](scenarios/climate.rs) uses the simulated I²C2 registers and an SHT3x
  peer on PB10/PB11. The synthetic bus runs at 100 kHz. A ready peer returns
  a complete frame immediately. A busy peer can refuse the read.
* [Fan settings](scenarios/fan.rs) cover the indicated reference revisions.
  The legacy fans do not attempt ZA5 climate acquisition.
* [Decision tests](scenarios/decision.rs) inject diagnosed faults and observe
  the resulting requests. They make no inference about raw ADC thresholds.
* [Restart tests](scenarios/storage.rs) retain two synthetic records across a
  warm reset. A record carries the board and format, an eight-bit sequence,
  eight bytes of settings and the project CRC. The header is written last.
  Interruptions before each word, a corrupt checksum, sequence wrap,
  out-of-range data with a valid CRC, device absence and reconnection are
  injected independently. This is a simulator journal,
  independent of OEM addresses, page programming and electrical brownouts.
* [Capacity cases](scenarios/capacity.rs) require every status to fit before
  a batch takes effect. No successful prefix may silently drop a trailing OFF.

Original firmware observations used to derive these cases are diagnostic.
A cold start with no previous clock setup reached an unsupported register before
UART on the fan images. CA4 required an initial GPIOC clock. The independent
probe starts with reset peripherals and runs under strict checking.
Consult the [fan](../../mcu/apps/fan/README.md) and
[humidifier](../../mcu/apps/humidifier/README.md) notes for application limits.

See [reference comparisons](comparison/README.md) for the public scenarios,
private input contract and evidence by revision.
