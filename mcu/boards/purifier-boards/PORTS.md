# Board bindings and register checks

[Documentation](../../../docs/README.md) · [Board comparison](../../../docs/apps/purifier/README.md) · [Build targets](../../../docs/development/build-targets.md)

All eight profiles share [the purifier application](../../apps/purifier/src/lib.rs).
The [3C revisions](../purifier/three_c.rs) and
[4 Lite](../purifier/rmb1_board.rs) use a [polling loop](../../apps/purifier/src/runtime/cooperative/mod.rs).
See [route assertions](tests/routes.rs) and the [segment profile comparison](../../../docs/apps/purifier/README.md#segment-display-controllers)
for their separate pin, timing and simulation checks.

## OLED resources

The [build adapter](../../xtask/src/board.rs) selects the [wiring](Cargo.toml) for the declared board. Each map supplies the pins,
peripherals and interrupt lines to [initialization](src/init.rs).
The [binding](src/board/pinout.rs) records the GPIO identities before the HAL
claims them. After setup it applies the declared serial slew and SPI pulls to
those pads. A reserved diagnostic pair has no active UART or interrupt handler.
The rail and release pins determine the [supply sequence](src/resources/motor.rs)
independently of the waveform and speed limits.

[Initialization](src/init.rs) returns the same [Ports](src/resources/mod.rs)
type on every OLED board. [Startup](../../apps/purifier/src/runtime/ports.rs)
calls `Ports::take_motor` once. The [motor](src/resources/motor.rs) owns
the fan output, interlocks, feedback and deadline. Each display and particle
receiver also has a single owner. The I²C buses are [shared](../../apps/purifier/src/runtime/shared_bus.rs)
among the EEPROM, tag reader, climate and gas sensors, and touch keys according to the
board wiring. A shared bus allows one transfer at a time. The
[control task](../../apps/purifier/src/runtime/control.rs) consumes key input
and applies product panel state and output requests on all five boards.
The input adapters handle physical touch, GPIO or the Smartmi serial panel.
The [drivers](src/drivers/) receive the selected board's pin map.

The [boot modules](src/boot/mod.rs) handle reset state and updates. The
[call entry](../../apps/purifier/src/boot/slot_entry.rs) counts attempts
in a [reserved RAM word](src/boot/call_record.rs) before
[slot handoff](src/boot/handoff.rs). Its [motor history](src/boot/retained_state/ram.rs)
uses the next three words on that board. Each board independently declares
SRAM or [backup registers](src/boot/retained_state/backup_registers.rs)
as the storage for runtime history.

## Reproduce the register checks

The probe covers all five OLED boards. For loader behaviour see the separate
[bootloader tests](../../../sim/stock-bootloader/README.md). Register checks
cannot establish electrical loads or motor dynamics. See the separate
[record of runs on real units](../../../docs/validation/units.md).

From `mcu`, use the pinned toolchain with `llvm-tools`, the ARM target,
and OpenSSL. No vendor firmware or capture files are needed.

```sh
cargo test --locked -p purifier-boards
for board in mb3 meb1 mb5 vb4 za1
do
    cargo xtask build --board "$board" --locked
done
cargo run --manifest-path ../sim/cortexsim/Cargo.toml --locked --release --example check_elf
```

[The CortexSim register probe](../../../sim/cortexsim/examples/check_elf.rs) loads each application ELF, executes reset through
the return from `purifier_boards::init` and inspects the resulting MMIO state.
It then calls the linked RPM driver and interrupt handlers directly. The
test supplies oscillator and PLL readiness, GPIO latches, pending interrupts
and timer expiry. It uses the workspace's optimized Rust calling convention
and the current event counter layout. An ABI or layout change may require
an update to the probe.

| Profile | Checked pins | Positive requests | FG edges | Contact stops | First PSC / ARR / CCR |
| --- | ---: | ---: | ---: | ---: | --- |
| [3H (mb3)](../../../docs/boards/purifier/ac-m6-b01.md) | 26 | 26 | 225 | 1 | 0 / 577319 / 288660 |
| [Elite (meb1)](../../../docs/boards/purifier/meb1-board.md) | 36 | 25 | 225 | 1 | 71 / 8509 / 4255 |
| [4 (mb5)](../../../docs/boards/purifier/mb5-board.md) | 31 | 22 | 225 | 2 | 71 / 8927 / 4463 |
| [4 Pro (vb4)](../../../docs/boards/purifier/ac-m15-sc-b01.md) | 32 | 22 | 225 | 2 | 576 / 1023 / 511 |
| [Smartmi (za1)](../../../docs/boards/purifier/za1-board.md) | 29 | 22 | 225 | 1 | 960 / 1189 / 594 |

The tachometer counts rising edges on 3H and falling edges on the other boards.
Repeated nominal speeds are intentional. Each table includes Auto, Sleep,
Favorite and any Manual entries. The probe checks disabled output on
startup and stop, PWM mode, polarity, pin assignment, IRQ vectors and
latched contact stops. It also checks the motor's deadline before arming and
after a synthetic expiry. Use [CortexSim](../../../sim/cortexsim/README.md)
for application interaction, serial traffic, sensor reads and display transfers.

## Wiring, clocks and interrupts

| Profile | SYS / APB1 MHz | Motor | Tach | Open contacts | MIIO / particles |
| --- | --- | --- | --- | --- | --- |
| [mb3](../purifier/ac_m6_b01.rs) | 56 / 28 | TIM5 ch2 PA1 | PA0 | PB4 | USART1 / USART6 |
| [meb1](../purifier/meb1_board.rs) | 72 / 36 | TIM3 ch2 PB5 active low | PB4 | PA5 | USART1 / USART2 |
| [mb5](../purifier/mb5_board.rs) | 72 / 36 | TIM2 ch2 PA1 | PA0 | PB4 / PD2 | USART1 / UART4 |
| [vb4](../purifier/ac_m15_sc_b01.rs) | 72 / 36 | TIM4 ch3 PB8 | PB9 | PC4 / PA5 | UART4 / USART2 |
| [za1](../purifier/za1_board.rs) | 120 / 60 | TIM2 ch2 PA1 | PA0 | PB4 | USART2 / UART4 |

- The [3H clock tree](../purifier/ac_m6_b01.rs) assumes a 16 MHz crystal and uses TIM2 for
  Embassy time. The other four boards use TIM5. Elite uses the native HSI16 PLL.
  The 4 uses HSE16 divided by two and multiplied by nine. Its unused
  ADC retains the F103 HAL's default prescaler.
- The Pro and Smartmi bootstrap on HSI, then use GD32 extended multipliers
  18 and 30 with high-drive status. [The adapter](src/clocks/mod.rs)
  reprograms TIM5 before its first use. The F103 HAL's private frequency
  table still describes bootstrap clocks. New peripherals on these boards
  must use [the effective frequencies](src/clocks/timing.rs). The
  [bus resolver](../../crates/bus-config/src/) combines those clocks with
  [device timing limits](../../crates/drivers/timing.rs) to derive SPI
  divisors, UART baud rates and I²C timings.
- An opening [contact edge](src/drivers/contacts/interrupts.rs) stops the
  [fan output](src/drivers/fan/gated_timer.rs) and sets a latch. The next
  sample consumes that latch and also reads the live contact levels.
  Pro EXTI9_5 handles PB9 feedback, PB7 key and PA5 contact from a single pending snapshot.
  Every OLED board runs its motor task on an independent interrupt executor.
  The first supervisor feed arms the independent one-pulse [deadline](../../../docs/apps/purifier/motor-deadlines.md),
  TIM3 on 4 Pro and TIM4 on the others. In normal operation a missed 20 ms
  deadline triggers an interrupt that disables PWM
  and any air treatment outputs, then resets the controller. Even with the
  interrupt masked, the timer gate stops the fan clock and the
  [watchdog](src/drivers/watchdog.rs) resets the unit.
- The [I²C driver](src/drivers/i2c.rs) uses a [blocking master](../../../docs/drivers/buses/i2c.md)
  with a 5 ms transaction timeout and masked event and error interrupts.
  The [shared EEPROM driver](../../crates/drivers/ee24/src/lib.rs) reads
  16-byte chunks and respects known page boundaries. Its largest write
  payload is 32 bytes, about 3.2 ms at 100 kHz before programming.
  A device's actual page size may be smaller or unknown.
- [Display transfers](src/drivers/oled.rs) use SPI2 TX on DMA1 channel 5 (GD32)
  or DMA1 stream 4 (STM32F412). Smartmi uses mode 3 and receives gestures
  through interrupt-buffered USART1. All other panels use mode 0.
- The [lights](src/drivers/lights/mod.rs) and [buzzer](src/drivers/buzzer/mod.rs)
  use the same [PWM channel setup](src/drivers/pwm.rs). On all five OLED
  boards each lamp timer starts with active channels at zero duty before
  its pins connect. The buzzer timer is silent before the driver
  [connects its output](src/board/idle.rs).
- [Air treatment](src/drivers/air_treatment.rs) switches the ionizer of 4 and 4 Pro on PC13 and
  plasma and UV of the Elite on PC11 and PB3. Every emergency stop switches them off.
