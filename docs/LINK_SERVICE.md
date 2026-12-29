# MIIO link service

[Property and event lookup](MIIO_PARITY.md) · [Extensions by board and sensor](MIIO_EXTENSIONS.md#applicability) · [Purifier profiles](PURIFIER_PROFILES.md)

The five OLED models use the same [MIIO line engine](../mcu/crates/miio-device/src/device.rs).
[HostLink](../mcu/crates/link-service/src/host_link.rs) applies incoming settings and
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
| [3H](PINMAP_MB3.md) | `zhimi.airpurifier.mb3` | USART1 PA9 / PA10 | Model, BLE, version | 1182 |
| [Elite](PINMAP_MEB1.md) | `zhimi.airp.meb1` | USART1 PB6 / PB7 | `echo off`, model, version, BLE | 7979 |
| [4](PINMAP_MB5.md) | `zhimi.airp.mb5` | USART1 PA9 / PA10 | Model, version, BLE | 5318 |
| [4 Pro](PINMAP_VB4.md) | `zhimi.airp.vb4` | UART4 PC10 / PC11 | Model, version, BLE | 4589 |
| [Smartmi](PINMAP_ZA1.md) | `zhimi.airpurifier.za1` | USART2 PA2 / PA3 | Model, version, BLE | 1167 |

The MCU sends `model <model>` and waits for each announcement's own `ok`
before advancing. An explicit refusal delays the retry by 300 ms. The
four-digit version combines two decimal digits each for minor and patch,
capped at 99 per component. [Service 91](MIIO_EXTENSIONS.md#faults-and-identity)
provides the full version. `down MIIO_model_req` and `down MIIO_mcu_version_req`
repeat just the requested line, at any time: also before the start sequence is
through, with the unit off and after a motor fault. Only the MCU update hold is
silent. The [common test](../sim/cortexsim/tests/functions/service_91.rs) requests the
model line on each board in these states.

## Line exchange

Lines contain up to 511 printable ASCII bytes followed by CR. An invalid
byte or overflow discards the line through the next CR. One reply can be
outstanding at a time. The reply timeout is 1 s. The MCU schedules `get_down`
when ready and free to send. The host can answer `down none` or supply one
command. Once the host probes service 91, the interval is 200 ms.

For a factory host, the interval follows the quiet stock UART exchanges measured
in CortexSim with offline and cloud replies.

| Model | Command poll interval |
| --- | ---: |
| 3H (mb3) | 180 ms |
| Elite (meb1) | 200 ms off, about 216 ms on |
| 4 (mb5) | 140 ms |
| 4 Pro (vb4) | 140 ms |
| Smartmi (za1) | 400 ms |

The host collects UART lines every 20 ms in this experiment. Elite's powered
interval is the mean of consecutive quiet exchanges, primarily 200 and 220 ms.
On 3H, Elite, 4 Pro and Smartmi, a successful command occupies an
additional 100 ms slot between polls. The result can go out immediately.
The 4 keeps the ordinary polling deadline during a command. Reports and
delayed replies also affect the gaps between polls.

All five OLED profiles query `net`. Elite, 4 and 4 Pro ask for `mac` without
retaining it. Elite and Smartmi ask for `country_code`. Only the 3H asks
for `time posix`, while connected to the cloud. A zero time is retried
after one second. A valid time defers the next request for an hour.
A failed metadata request does not stall the command poll.
The [segment panel applications](../sim/cortexsim/firmware/segmented/README.md)
bind [numeric MIoT properties](../mcu/apps/purifier/src/miot/mod.rs) to the
same purifier controller. Their [radio profiles](../mcu/crates/profiles/src/segmented.rs)
define the identity and quiet poll intervals of 140 ms on mb4, 180 ms on mb4a
and 200 ms on rmb1. The [telemetry policy](../mcu/apps/purifier/src/miot/telemetry.rs)
sets the order of startup queries and reports. The polled applications refuse
MCU update requests.

The segment panel profiles accept the [segment subset of service 91](MIIO_EXTENSIONS.md#segment-panel-profiles)
through the same numeric exchange. A version probe enables its change
reports while the radio sends poll replies. With a quiet or unprobed radio,
the ordinary profile keeps its factory report schedule.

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

## Reports and events

- A factory radio receives [product-specific packets](../mcu/crates/miio-device/src/device/factory/packets.rs).
  Boot, cloud synchronization, power transitions and sensor warm-up have
  separate schedules. A filter refresh can repeat an unchanged value.
  Smartmi includes the gas index in its cloud snapshot. Sampling the gas
  sensor alone does not trigger a new frame. GET still reads the latest value.
- Each packet requires its own acknowledgement. An explicit `error` defers
  retries by 5 s. A missing reply leaves a factory packet pending. A
  superseding power transition cancels the previous power sequence.
- A host that probes 91:1 gets a complete report of available fields, then
  deltas relative to its last acknowledged report. A timeout invalidates
  this baseline.
  Motor feedback, target speed and door state remain readable at their
  mapped addresses and enter notifications after the host probes 91:1.
- With a factory host, Elite and Smartmi send ordinary reports and events
  only while connected to the cloud. GET and SET still work offline.
  Reconnection publishes current state without replaying old openings.
  Elite attempts the OFF report before event 9:4. A missing acknowledgement
  cannot block subsequent polls. After 3 s without a poll reply both profiles
  require a fresh network state before publishing to a factory host.
  The ESP32 update state survives a silent restart until the next network
  reply. An extended host can receive local telemetry independently of
  Xiaomi cloud connectivity.
- Ordinary `event_occured S E` messages use a four-entry queue and up to
  three sends per event. The product selects the [event numbers](MIIO_PARITY.md#actions-and-events).
  A short contact pulse can be retained even if the contact has closed by
  the time the link samples it.
- The [3H panel](PANEL_INPUT.md#3h) can request `restore` for network reset
  or factory reset. The MCU sends it up to three times until acknowledged.

## Service 91

A GET of `91:1` arms extension notifications and, on OLED profiles, panel commissioning.
The MCU sends extension changes in their own `properties_changed` lines,
spaced by at least 200 ms. After 3 s without a poll reply it disarms,
restarts identification and dismisses pairing and identify feedback.
The application consumes `HostLink::take_qr` before `HostLink::take_identify`
so disarming can cancel both. Direct reads and writes are handled even
when unsolicited extension traffic is disabled.

See [the applicability table](MIIO_EXTENSIONS.md#applicability) for the
fault mask, particle sensor fields, pairing, identify, [Auto curves](AUTO_CURVE.md)
and conditional writes. The presence of a shared parser alone does not
guarantee a sensor reading or a board output.

## Application integration

The application passes the board's model to `HostLink::new`. It selects the
[profile](../mcu/crates/profiles/src/wire.rs) that determines startup, bindings,
report order and quiet properties. The same [control cycle](../mcu/crates/purifier-runtime/src/cycle.rs)
processes the sensor mailboxes, controller settings, [panel](PANEL_INPUT.md)
and supervisor observations for the five OLED models. It holds demand at zero until
[settings](DRIVER_EEPROM.md) are settled. The motor supervisor receives RPM.
The 3H retains its whole-Hz curve resolution on the wire and in the ramp.

`FwVersion::running` reports the version retained in a signed header on the 3H
when available. Otherwise the application reports the workspace version and
the build number provided by the packaging tool.

## MCU update hold

`down update_fw` suppresses further application traffic and requests zero
motor demand. The [application](../mcu/apps/purifier/src/runtime/update.rs)
selects the receiver. On **3H**, the application
silences the buzzer and waits for standstill or the 1 s stop deadline.
It allows up to 60 ms for the UART to drain, waits 5 ms and checks
standstill and the deadline again before [update entry](UPDATE_ENTRY.md).
The [stock bootloader](STOCK_BOOTLOADER.md) handles the transfer. After
restart the host can read `91:4` and `91:5` to compare length, CRC and version.

**4, 4 Pro and Smartmi** [hand over to their loader](UPDATE_ENTRY.md#4-4-pro-and-smartmi).
**Elite** [takes the file itself](UPDATE_ENTRY.md#elite). The independent
[host update screen](UI_OLED.md#update-progress) does not initiate an MCU update.

## Tests

[Device tests](../mcu/crates/miio-device/tests/) exercise parsing, deadlines
and acknowledgment handling. [HostLink tests](../mcu/crates/link-service/tests/)
exercise controller effects and service 91. The [link suite](../sim/cortexsim/tests/link.rs) shares startup,
[host loss and noisy-link scenarios](../sim/cortexsim/tests/link/host_commands.rs)
across all five boards. The [transfer image scenarios](../sim/cortexsim/tests/link/start_and_link.rs)
add profile-specific settings and transfer checks.
