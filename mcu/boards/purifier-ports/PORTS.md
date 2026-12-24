# Emulator board bindings

[Documentation](../../../docs/README.md) · [Board comparison](../../../docs/PURIFIER_PROFILES.md) · [3H pin map](../../../docs/PINMAP_AC-M6-B01.md)

Elite, 4, 4 Pro and Smartmi share [app-purifier](../../apps/app-purifier/src/main.rs).
Each target selects a separate [peripheral configuration](Cargo.toml).
The pin maps below cover all GPIOs inferred from the stock firmware,
including pins deliberately left untouched by the simulator. The Rust
application uses the [board bindings](src/board.rs) for emulation only.
These tests establish register behavior. Electrical loads, motor dynamics
and physical bootloader compatibility require separate evidence.

## Reproduce the register checks

From `mcu`, use the pinned toolchain with `llvm-tools`, the ARM target,
Python 3 and Unicorn 2.1. No vendor firmware or capture files are needed.

```sh
cargo test --locked -p purifier-ports
for board in meb1 mb5 vb4 za1
do
    cargo xtask build --release --board "$board" --locked
done
python3 boards/purifier-ports/check_elf.py
```

[The probe](check_elf.py) loads each application ELF, executes reset through
the return from `purifier_ports::init` and inspects the resulting MMIO state.
It then calls the linked RPM driver and interrupt handlers directly. The
test supplies oscillator and PLL readiness, GPIO latches, pending interrupts
and timer expiry. It uses the workspace's optimized Rust calling convention
and the current event counter layout. An ABI or layout change may require
an update to the probe.

| Profile | Checked pins | Positive requests | Falling FG edges | Contact stops | First PSC / ARR / CCR |
| --- | ---: | ---: | ---: | ---: | --- |
| [Elite (meb1)](../../../docs/PINMAP_MEB1.md) | 34 | 25 | 225 | 1 | 71 / 8509 / 4255 |
| [4 (mb5)](../../../docs/PINMAP_MB5.md) | 31 | 22 | 225 | 2 | 71 / 8927 / 4463 |
| [4 Pro (vb4)](../../../docs/PINMAP_VB4.md) | 32 | 22 | 225 | 2 | 576 / 1023 / 511 |
| [Smartmi (za1)](../../../docs/PINMAP_ZA1.md) | 29 | 22 | 225 | 1 | 960 / 1189 / 594 |

The Elite map lists 36 stock assignments. The probe checks 34 claimed
pins and verifies that PB3 and PC11 are not configured as GPIO outputs.
For the other three boards all listed GPIOs are checked.

Repeated nominal speeds are intentional. Each table includes Auto, Sleep,
Favorite and any Manual entries. The probe checks disabled output on
startup and stop, PWM mode, polarity, pin assignment, IRQ vectors and
latched contact stops. It also checks the Pro deadline before arming and
after a synthetic expiry. Use [CortexSim](../../../sim/cortexsim/tests/products.rs)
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
  18 and 30 with high-drive status. [The adapter](src/board/clocks.rs)
  reprograms TIM5 before its first use. The F103 HAL's private frequency
  table still describes bootstrap clocks. New peripherals on these boards
  must use [the effective frequencies](src/timing.rs). The port supplies
  explicit SPI divisors, UART BRR and I²C timings. Smartmi uses 60 / 300 / 60
  for FREQ, CCR and TRISE on both buses.
- A rising contact edge directly removes PWM and sets a latch. The next
  sample consumes that latch and also reads the live contact levels.
  Pro EXTI9_5 handles PB9, PB7 and PA5 from a single pending snapshot.
  The first drive call arms the independent Pro TIM3 one-pulse deadline.
  Its IRQ stops PWM and latches a failure at 150 ms. Masking the IRQ can
  delay that stop. No independent hardware gate has been demonstrated
  for these four boards.
- I²C uses blocking HAL transfers with the same 5 ms transaction timeout
  and masked event/error interrupt lines as 3H. The shared EEPROM driver
  reads 16-byte chunks. A full 32-byte page write takes about 3.2 ms at
  100 kHz before the device's separate programming interval.
- The [Smartmi application](../../apps/app-purifier/Cargo.toml) selects
  `za1-dma` for SPI2 mode 3 TX on DMA1 channel 5. USART1 gestures use
  interrupt buffering. The standalone `za1` binding also permits polled
  mode 3. Other [panels](../../../docs/DRIVER_OLED.md) use polled SPI2 mode 0.
- [Reserved alternate functions](src/board/idle.rs) keep diagnostic UARTs idle, on
  Elite and Smartmi the indicator timers too, and the tone timers on all but the 4 Pro. Simulated initial GPIO levels do not establish the
  electrical function of a pin. Elite PB3 and PC11 stay untouched.
  Ionization stays low on the 4 and 4 Pro. No UV, plasma or ionization
  command drives an output.
