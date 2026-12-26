# Board bindings of Elite, 4, 4 Pro and Smartmi

[Documentation](../../../docs/README.md) · [Board comparison](../../../docs/PURIFIER_PROFILES.md) · [3H pin map](../../../docs/PINMAP_AC-M6-B01.md)

All five boards share [the purifier application](../../apps/purifier/src/main.rs).
Each target selects a separate [peripheral configuration](Cargo.toml).
The pin maps below cover all GPIOs inferred from the stock firmware. The
[bindings](src/ports/init.rs) set them up. The tests on this page establish register
behavior, no electrical loads or motor dynamics. [Runs on real units](../../../docs/UNITS.md)
are listed apart.

## Reproduce the register checks

From `mcu`, use the pinned toolchain with `llvm-tools`, the ARM target,
Python 3, pyelftools and Unicorn 2.1. No vendor firmware or capture files are needed.

```sh
cargo test --locked -p purifier-boards
for board in meb1 mb5 vb4 za1
do
    cargo xtask build --board "$board" --locked
done
python3 boards/purifier-boards/check_elf.py
```

[The probe](check_elf.py) loads each application ELF, executes reset through
the return from `purifier_boards::init` and inspects the resulting MMIO state.
It then calls the linked RPM driver and interrupt handlers directly. The
test supplies oscillator and PLL readiness, GPIO latches, pending interrupts
and timer expiry. It uses the workspace's optimized Rust calling convention
and the current event counter layout. An ABI or layout change may require
an update to the probe.

| Profile | Checked pins | Positive requests | Falling FG edges | Contact stops | First PSC / ARR / CCR |
| --- | ---: | ---: | ---: | ---: | --- |
| [Elite (meb1)](../../../docs/PINMAP_MEB1.md) | 36 | 25 | 225 | 1 | 71 / 8509 / 4255 |
| [4 (mb5)](../../../docs/PINMAP_MB5.md) | 31 | 22 | 225 | 2 | 71 / 8927 / 4463 |
| [4 Pro (vb4)](../../../docs/PINMAP_VB4.md) | 32 | 22 | 225 | 2 | 576 / 1023 / 511 |
| [Smartmi (za1)](../../../docs/PINMAP_ZA1.md) | 29 | 22 | 225 | 1 | 960 / 1189 / 594 |

Repeated nominal speeds are intentional. Each table includes Auto, Sleep,
Favorite and any Manual entries. The probe checks disabled output on
startup and stop, PWM mode, polarity, pin assignment, IRQ vectors and
latched contact stops. It also checks the motor's deadline before arming and
after a synthetic expiry. Use [CortexSim](../../../sim/cortexsim/tests/four_boards/main.rs)
for application interaction, serial traffic, sensor reads and display transfers.

## Clock and interrupt ownership

| Profile | SYS / APB1 MHz | Motor | Tach | Open contacts | MIIO / particles |
| --- | --- | --- | --- | --- | --- |
| meb1 | 72 / 36 | TIM3 ch2 PB5 active low | PB4 | PA5 | USART1 / USART2 |
| mb5 | 72 / 36 | TIM2 ch2 PA1 | PA0 | PB4 / PD2 | USART1 / UART4 |
| vb4 | 72 / 36 | TIM4 ch3 PB8 | PB9 | PC4 / PA5 | UART4 / USART2 |
| za1 | 120 / 60 | TIM2 ch2 PA1 | PA0 | PB4 | USART2 / UART4 |

- TIM5 supplies 1 MHz Embassy ticks. Elite uses the native HSI16 PLL.
  The 4 uses HSE16 divided by two and multiplied by nine. Its unused
  ADC retains the F103 HAL's default prescaler.
- The Pro and Smartmi bootstrap on HSI, then use GD32 extended multipliers
  18 and 30 with high-drive status. [The adapter](src/ports/clock_tree.rs)
  reprograms TIM5 before its first use. The F103 HAL's private frequency
  table still describes bootstrap clocks. New peripherals on these boards
  must use [the effective frequencies](src/board/timing.rs). The port supplies
  explicit SPI divisors, UART BRR and I²C timings. Smartmi uses 60 / 300 / 60
  for FREQ, CCR and TRISE on both buses.
- A rising contact edge directly removes PWM and sets a latch. The next
  sample consumes that latch and also reads the live contact levels.
  Pro EXTI9_5 handles PB9, PB7 and PA5 from a single pending snapshot.
  The first supervisor feed arms the independent one-pulse [deadline](../../../docs/SUPERVISOR_DEADLINE.md),
  TIM3 on 4 Pro and TIM4 on the others. Its IRQ stops PWM and what charges the
  air at 20 ms and resets. Even with the IRQ masked, the timer gate
  stops the fan clock. The watchdog resets the unit.
- I²C uses [a blocking master of its own](../../../docs/DRIVER_I2C.md) with the same 5 ms transaction timeout
  and masked event/error interrupt lines as 3H. The shared EEPROM driver
  reads 16-byte chunks. A full 32-byte page write takes about 3.2 ms at
  100 kHz before the device's separate programming interval.
- [Display transfers](src/shared/oled.rs) use SPI2 TX on DMA1 channel 5 (GD32)
  or DMA1 stream 4 (STM32F412). Smartmi uses mode 3 and receives gestures
  through interrupt-buffered USART1. All other panels use mode 0.
- [Reserved alternate functions](src/board/idle.rs) keep diagnostic UARTs idle, and the
  timer pins of the [lights](src/ports/light.rs) and tones low until those start.
  Initial GPIO levels do not establish the electrical function of a pin.
- [One module](src/ports/air_treatment.rs) switches the ionizer of 4 and 4 Pro on PC13 and
  plasma and UV of the Elite on PC11 and PB3. Every emergency stop switches them off.
