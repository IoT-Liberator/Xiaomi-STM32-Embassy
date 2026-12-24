# MIIO link service

[Property and event lookup](MIIO_PARITY.md) · [Extensions by board and sensor](MIIO_EXTENSIONS.md#applicability) · [Purifier profiles](PURIFIER_PROFILES.md)

All five applications use the same [MIIO line engine](../mcu/crates/miio-device/src/lib.rs).
[Front](../mcu/crates/link-service/src/front.rs) applies incoming settings and
actions to the controller, converts application snapshots into wire values
and exposes pending panel requests. The board supplies UART I/O, the clock,
sensor data, storage and motor supervision.

## Startup

The link runs at 115200 baud, 8N1. Pins are listed from the MCU's perspective.
The model selects the startup sequence and [wire bindings](../mcu/crates/profiles/src/wire.rs).
A version announcement is `mcu_version <ver>`. A BLE announcement is
`ble_config set <product> <ver>`.

| Product | Model | UART TX / RX | Order | BLE product |
|---|---|---|---|---:|
| [3H](PINMAP_AC-M6-B01.md) | `zhimi.airpurifier.mb3` | USART1 PA9 / PA10 | Model, BLE, version | 1182 |
| [Elite](PINMAP_MEB1.md) | `zhimi.airp.meb1` | USART1 PB6 / PB7 | `echo off`, model, version, BLE | 7979 |
| [4](PINMAP_MB5.md) | `zhimi.airp.mb5` | USART1 PA9 / PA10 | Model, version, BLE | 5318 |
| [4 Pro](PINMAP_VB4.md) | `zhimi.airp.vb4` | UART4 PC10 / PC11 | Model, version, BLE | 4589 |
| [Smartmi](PINMAP_ZA1.md) | `zhimi.airpurifier.za1` | USART2 PA2 / PA3 | Model, version | — |

The MCU sends `model <model>` and waits for each announcement's own `ok`
before advancing. An explicit refusal delays the retry by 300 ms. The
four-digit version combines two decimal digits each for minor and patch,
capped at 99 per component. [Service 91](MIIO_EXTENSIONS.md#faults-and-identity)
provides the full version. `down MIIO_model_req` and `down MIIO_mcu_version_req`
repeat just the requested line, at any time: also before the start sequence is
through, with the unit off and after a motor fault. Only the MCU update hold is
silent. The [common test](FUNCTIONS.md) asks every model in these states.

## Line exchange

Lines contain up to 511 printable ASCII bytes followed by CR. An invalid
byte or overflow discards the line through the next CR. One reply can be
outstanding at a time. The reply timeout is 1 s. The MCU sends `get_down`
every 200 ms when ready and free to send. The host can answer `down none`
or supply one command.

| Command after `down` | Behavior |
|---|---|
| `get_properties S P ...` | Return a result code and any available value for each property |
| `set_properties S P V ...` | Apply each request in order, then return one result code per write |
| `action S A` | Run the selected profile's action |
| `MIIO_net_change <state>` | Update the network indicator. `updating` also accepts a [percentage](UI_OLED.md#update-progress) |
| `update_fw` | Enter [MCU update hold](#mcu-update-hold) |
| Unknown command name | Reply `error "command error" -5001` |

The [parser](../mcu/crates/miio-device/src/line.rs) accepts up to 32 GET or
SET entries. A GET result stops at the last complete entry that fits the line.
The SET parser retains only the first quoted value in a batch. Send text
writes separately. A successful setting request can change a target while
the [motor supervisor](SUPERVISOR.md) still inhibits output.

After 5 s the MCU can query `net` once and `time posix` between polls.
A positive time sets the next query one hour later. Without a valid time
the retry interval is one minute. The returned network state feeds the
[OLED](UI_OLED.md).

## Reports and events

- `properties_changed` sends the profile's available reportable fields
  when their values differ from the last acknowledged snapshot. Unsupported
  readings are omitted. An explicit `error` defers the next report by 5 s.
  A timeout clears the pending transmission without acknowledging it.
- Ordinary `event_occured S E` messages use a four-entry queue and up to
  three sends per event. The product selects the [event numbers](MIIO_PARITY.md#actions-and-events).
  A short contact pulse can be retained even if the contact has closed by
  the time the link samples it.
- The [3H panel](PANEL_INPUT.md#3h) can request `restore` for network reset
  or factory reset. The MCU sends it up to three times until acknowledged.

## Service 91

A GET of `91:1` arms extension notifications and panel commissioning.
The MCU sends extension changes in their own `properties_changed` lines,
spaced by at least 200 ms. After 3 s without a poll reply it disarms,
restarts identification and dismisses pairing and identify feedback.
The application consumes `Front::take_qr` before `Front::take_identify`
so disarming can cancel both. Direct reads and writes are handled even
when unsolicited extension traffic is disabled.

See [the applicability table](MIIO_EXTENSIONS.md#applicability) for the
fault mask, particle sensor fields, pairing, identify, [Auto curves](AUTO_CURVE.md)
and conditional writes. The presence of a shared parser alone does not
guarantee a sensor reading or a board output.

## Application integration

On 3H, [the control task](../mcu/apps/app-3h/src/control.rs) owns USART1,
the settings controller and `Front::new`. It restores recognized
[EEPROM settings](DRIVER_EEPROM.md) and publishes fan-clock demand through
`DEMAND_HZ`. The [supervisor](../mcu/apps/app-3h/src/main.rs) runs on an
interrupt executor. A [status word](../mcu/apps/app-3h/src/status.rs)
preserves current levels and new assertions between passes. The motor
[deadline](SUPERVISOR_DEADLINE.md) is independent of link scheduling.
UART read and write errors delay the control task by 10 ms.

For Elite, 4, 4 Pro and Smartmi, [Appliance](../mcu/apps/app-purifier/src/lib.rs)
uses `Front::for_product` to select both the wire map and a matching
nominal-RPM controller. The [main loop](../mcu/apps/app-purifier/src/main.rs)
drains buffered input, applies local actions, supervises the requested RPM
and supplies the resulting snapshot to `poll_tx`. These applications run in
simulation. They have separate storage and [panel](PANEL_INPUT.md) paths.

## MCU update hold

`down update_fw` suppresses further application traffic and requests zero
motor demand. On **3H**, [the application](../mcu/apps/app-3h/src/control.rs)
silences the buzzer and waits for standstill or the 1 s stop deadline.
It flushes UART, waits 5 ms, checks again and invokes [update entry](UPDATE_ENTRY.md).
The [stock bootloader](STOCK_BOOTLOADER.md) handles the transfer. After
restart the host can read `91:4` and `91:5` to compare length, CRC and version.

On **Elite, 4 and Smartmi** the application stays in the quiet hold until
restart. **4, 4 Pro and Smartmi** [hand over to their loader](UPDATE_ENTRY.md#4-4-pro-and-smartmi). **Elite** ignores the request. The independent [host update screen](UI_OLED.md#update-progress)
does not initiate an MCU update.

## Tests

[Device tests](../mcu/crates/miio-device/tests/) exercise parsing, deadlines
and acknowledgment handling. [Front tests](../mcu/crates/link-service/tests/)
exercise controller effects and service 91. The simulation has separate [3H link](../sim/cortexsim/tests/link.rs)
and [other product](../sim/cortexsim/tests/products.rs) suites.
