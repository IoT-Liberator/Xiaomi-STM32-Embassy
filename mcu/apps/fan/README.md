# Smartmi fan application

The library runs the settings and property logic for three exact model IDs.
The [board profiles](../../boards/fan-boards/src/lib.rs) identify which UART
dialect is observed for each model, along with known pins and peripherals.
The [shared link](../../crates/smartmi-link/src/lib.rs) owns UART framing.

| Model ID | MCU versions inspected | Property dialect | Evidence |
| --- | --- | --- | --- |
| `zhimi.fan.za3` | 0013 | Named MiIO | Offline inspection and [public UART observations](https://github.com/deviant-aut/esphome-zhimi-miio/blob/main/docs/PROTOCOL.md) |
| `zhimi.fan.za4` | 0013, 0014 | Named MiIO | Offline inspection confirms the same implemented setter names as za3. The settings model uses the za3 observations for argument syntax and ranges pending za4 captures. |
| `zhimi.fan.za5` | 0018, 0024 | Numeric MIoT | Offline inspection establishes the dialect. [Published MIoT properties](https://home.miot-spec.com/spec/zhimi.fan.za5) provide the candidate IDs and ranges. On-device UART parity for individual properties is unverified. |

Both dialects model power, speed, wind mode, oscillation, swing angle, child
lock, buzzer, display brightness and an off delay. The application stores a
requested gear or a percentage without inferring the conversion between them.
Defaults describe a fresh simulation, with demand initially off. On za5 a
simulator can supply a climate sample, or leave it unavailable. The library
exposes no board startup, motor commands, profile for the stock loader, or
release image. Motor power, feedback, protection and PCB population need
physical qualification before implementing any of those paths.

From the MCU workspace, run `cargo test -p fan -p fan-boards` for the
hand-authored fixtures. Board tests distinguish static observations from
deployment support. Application tests check UART exchanges and settings,
including legacy power-off rejection, mode changes, and numeric range handling.
