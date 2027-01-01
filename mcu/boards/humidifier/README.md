# CA4 board observations

See the [Smartmi board comparison](../../../docs/boards/humidifier/ca4.md)
for the pin map, revision differences and scenario evidence.

The [provisional board map](ca4.rs) records observations from
the CA4 0017 application in one `board!` declaration.
The [shared probe adapter](../stm32f0-wiring/probe.rs) derives USART
muxes from the pins and identifies the EEPROM bus by its transactions.
The [humidifier adapter](lib.rs) binds the observed GPIO groups.
The [product](../../products/humidifier/ca4/mod.rs)
owns the radio identity and operating limits.
The image starts at 0x08002000, configures SYSCLK nominally at 48 MHz and
sets up a Cortex-M0 peripheral layout consistent with STM32F0. The bootloader
is absent from the capture. The silicon marking, package, configuration
across board revisions and bootloader contract require physical evidence.

The radio UART is USART1 on PA9/PA10, AF1, at 115200 baud with 8N1. A
[community board report](https://github.com/dhewg/esphome-miot/issues/26)
and a [tested radio configuration](https://github.com/dhewg/esphome-miot/pull/32)
corroborate the UART rate and numeric MIoT dialect. USART2 uses PA2/PA3,
AF1, at 9600 baud with 8N1 and receive DMA. Its peer and message format
beyond the observed exchanges are unconfirmed.

The PB10/PB11 software I²C transactions match an EEPROM at address 0x50
and alternative climate sensors at 0x40 and 0x44. Address 0x44 transactions
match SHT3x. The address 0x40 transactions are consistent with an HDC-family
part. PB8/PB9 carry traffic to 0x10 and PC13 is configured for an external
interrupt in that code path. The identity of the part at 0x10 and its
relationship to the water-level sensor are still unknown. The display has
a separate serial interface on PA0, PA1 and PC14.

The stock application sequences PB12–PB15, toggles PA8 and counts PA11
pulses. It also produces an audible PWM on PB5. The profile does not bind
these GPIOs to a motor or buzzer driver. Motor functions, polarity,
safe-off levels, electrical interfaces and interlocks need device
qualification before adding an output adapter. The profile only builds as a
library and supplies no image or HAL initialization.

Use `cargo xtask inspect --product ca4 --explain` from `mcu/` to see the
checked probe resources. The product resolver checks GPIO and USART
ownership against the STM32F030C8 register-map model and derives nominal
radio and auxiliary dividers. Both observed software I²C buses reserve
their actual pads without assuming a hardware controller or electrical
timing. The auxiliary DMA lane, NVIC priority, audible PWM timer and
actuator ownership remain unconfirmed. The register-map check establishes
compatibility of the observed subset.
