# Simulating an appliance on the STM32F030

[Fan controls](../../../../docs/apps/fan/README.md) · [Humidifier controls](../../../../docs/apps/humidifier/README.md) · [Board maps](../../../../docs/boards/smartmi.md)

The [runner](../../tests/fan_humidifier/machine.rs) executes a freestanding ARMv6-M [probe](src/main.rs)
on the pinned CortexSim STM32F030C8 model. Each scenario exercises the application's
actual property handlers, UART parser, reply formatter and timers. It does not run
a vendor image. The choice of simulator does not identify a physical chip.

From the [MCU workspace](../../../../mcu/), with its pinned toolchain active, run

```sh
rustup target add thumbv6m-none-eabi
cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test fan_humidifier
```

The test builds the probe once and loads its ELF segments for each scenario.
The [reset harness](BOOT.md) supplies a synthetic handoff and two vector
tables. Neither table nor the handoff is in the ELF. There is no slot header,
device loader or actuator driver. Never convert the probe to a device image.

## Where the simulation boundary lies

* [Clock and GPIO](../../../../mcu/boards/stm32f0-wiring/peripherals/mod.rs) select 48 MHz from HSI/2 × 12. The
  [radio](../../../../mcu/boards/stm32f0-wiring/peripherals/uart.rs) uses the profile's pins, alternate function and baud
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

[Numeric and named transcripts](../../../comparison/smartmi/scenarios.rs) specify expected model,
MCU and BLE lines independently for each simulated reference revision.
[Session tests](../../tests/fan_humidifier/reports.rs) check coalesced changes, missing and late
acknowledgements, repeated losses of a correction back to the original value,
and observations that disappear or change while a report is in flight.
The simulation starts with power off. It uses project poll and reply intervals.
It does not reproduce every stock host query, retry period or autonomous restore.

* [CA4](../../tests/fan_humidifier/ca4.rs) receives raw SHT3x bytes and separate water, fault
  and speed observations. The optional [software I²C peer](../../tests/fan_humidifier/ca4_bus.rs)
  checks GPIO edges on PB10/PB11, address and command ACKs, both CRCs and
  recovery. Each SCL half-cycle lasts at least 5 µs in the 48 MHz model.
  The probe derives this interval from the shared clock configuration.
  It assumes ideal pull-ups and immediate data. Clock stretching,
  conversion time, other accessories and the HDC device remain unverified.
* [ZA5](../../tests/fan_humidifier/climate.rs) uses the simulated I²C2 registers and an SHT3x
  peer on PB10/PB11. The shared [timing calculation](../../../../mcu/crates/bus-config/src/i2c.rs)
  configures the synthetic bus for 100 kHz. A ready peer returns
  a complete frame immediately. A busy peer can refuse the read.
* [Fan settings](../../tests/fan_humidifier/fan.rs) cover the indicated reference revisions.
  The legacy fans do not attempt ZA5 climate acquisition.
* The optional [TIM15 input test](../../tests/fan_humidifier/capture.rs) arms capture with
  mailbox offset 0x78 on a fan profile. It observes rising edges on PA3,
  a 1 MHz simulated counter and overcapture. Offsets 0x7c, 0x80 and 0x84
  expose the sample count, most recent timestamp and overrun count.
  The ARM probe polls the input. It never enables a timer output, interprets
  timestamps as motor speed or starts a fan in response to an edge.
* The [virtual panel](../../tests/fan_humidifier/panel.rs) supplies one decoded gesture in
  the mailbox at offset 0x74. Speed, swing and stop use values 1, 2 and 3.
  The probe consumes each gesture once and discards requests on reset or
  during a trip. A separate input at 0x88 supplies a held stop to ZA3
  and ZA4. Only 1 asserts it. The probe samples this level after each
  command so unlocking while held can cancel the running request. Reset
  clears the input. No floating GPIO level becomes a panel request.
* [Decision tests](../../tests/fan_humidifier/decision.rs) inject diagnosed faults and observe
  the resulting requests. They make no inference about raw ADC thresholds.
* [Restart tests](../../tests/fan_humidifier/storage.rs) retain two synthetic records across a
  warm reset. A record carries the reference selector and format, an eight-bit sequence,
  eight bytes of settings and the project CRC. The header is written last.
  Interruptions before each word, a corrupt checksum, sequence wrap,
  out-of-range data with a valid CRC, device absence and reconnection are
  injected independently. This is a simulator journal,
  independent of OEM addresses, page programming and electrical brownouts.
* [Capacity cases](../../tests/fan_humidifier/capacity.rs) require every status to fit before
  a batch takes effect. No successful prefix may silently drop a trailing OFF.

Original firmware observations used to derive these cases are diagnostic.
The fan references access reserved timer words on the simulated MCU.
CA4 required an initial GPIOC clock. The independent
probe starts with reset peripherals and runs under strict checking.
Consult the [fan](../../../../mcu/apps/fan/README.md) and
[humidifier](../../../../mcu/apps/humidifier/README.md) notes for application limits.

See [reference comparisons](../../../comparison/smartmi/README.md) for the public scenarios,
private input contract and evidence by revision.
