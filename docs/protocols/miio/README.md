# MIIO link service

[Numeric MIoT and named MiIO](../miot/README.md) · [Product declarations](../../products/README.md)

[Property and event lookup](properties.md) · [Extensions by board and sensor](../service-91/README.md#applicability) · [Purifier profiles](../../apps/purifier/README.md)

The 3C and 4 Lite have a [numeric exchange](#segment-panel-exchange).
The five OLED models use the same [MIIO line engine](../../../mcu/crates/miio-device/src/device.rs).
[HostLink](../../../mcu/crates/link-service/src/host_link.rs) applies incoming settings and
actions to the controller, converts application snapshots into wire values
and exposes pending panel requests. The board supplies UART I/O, the clock,
sensor data, storage and motor supervision.

## Startup

All eight links run at 115200 baud, 8N1. Pins are listed from the MCU's perspective.
On OLED profiles the [product](../../products/purifier/README.md) selects the
startup sequence and [wire bindings](../../../mcu/products/purifier/protocol.rs).
A version announcement is `mcu_version <ver>`. A BLE announcement is
`ble_config set <product> <ver>`.

| Product | Model | UART TX / RX | Order | BLE product |
|---|---|---|---|---:|
| [3H](../../boards/purifier/ac-m6-b01.md) | `zhimi.airpurifier.mb3` | USART1 PA9 / PA10 | Model, BLE, version | 1182 |
| [Elite](../../boards/purifier/meb1-board.md) | `zhimi.airp.meb1` | USART1 PB6 / PB7 | `echo off`, model, version, BLE | 7979 |
| [4](../../boards/purifier/mb5-board.md) | `zhimi.airp.mb5` | USART1 PA9 / PA10 | Model, version, BLE | 5318 |
| [4 Pro](../../boards/purifier/ac-m15-sc-b01.md) | `zhimi.airp.vb4` | UART4 PC10 / PC11 | Model, version, BLE | 4589 |
| [Smartmi](../../boards/purifier/za1-board.md) | `zhimi.airpurifier.za1` | USART2 PA2 / PA3 | Model, version, BLE | 1167 |

The MCU sends `model <model>` and waits for each announcement's own `ok`
before advancing. An explicit refusal delays the retry by 300 ms. The
four-digit version combines two decimal digits each for minor and patch,
capped at 99 per component. [Service 91](../service-91/README.md#faults-and-identity)
provides the full version. `down MIIO_model_req` and `down MIIO_mcu_version_req`
repeat just the requested line, at any time: also before the start sequence is
through, with the unit off and after a motor fault. Only the MCU update hold is
silent. The [common test](../../../sim/cortexsim/tests/functions/service_91.rs) requests the
model line on each board in these states.

## Line exchange

Lines contain up to 511 printable ASCII bytes followed by CR. An invalid
byte or overflow discards the line through the next CR. One reply can be
outstanding at a time. The reply timeout is 1 s. The MCU schedules `get_down`
when ready and free to send. The host can answer `down none` or supply one
command. On OLED boards a service 91 probe sets the interval to 200 ms.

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

The OLED link handles the commands below.

| Command after `down` | Behavior |
|---|---|
| `get_properties S P ...` | Return a result code and any available value for each property |
| `set_properties S P V ...` | Apply each request in order, then return one result code per write |
| `action S A` | Run the selected profile's action |
| `MIIO_net_change <state>` | Update the network indicator. `updating` also accepts a [percentage](../../apps/purifier/oled.md#update-progress) |
| `update_fw` | Enter [MCU update hold](#mcu-update-hold) |
| Unknown command name | Reply `error "command error" -5001` |

The [parser](../../../mcu/crates/miio-device/src/line.rs) accepts up to 32 GET or
SET entries. A GET result stops at the last complete entry that fits the line.
The SET parser retains only the first quoted value in a batch. Send text
writes separately. A successful setting request can change a target while
the [motor supervisor](../../apps/purifier/motor-supervision.md) still inhibits output.

## Segment panel exchange

The [numeric link](../../../mcu/crates/miot-session/src/identity.rs) announces
`model`, `mcu_version` and `ble_config set` in that order. The four-digit
version reproduces the factory exchange. Read `91:5` for the running
firmware. Each [profile](../../../mcu/products/purifier/numeric.rs) schedules
its own delay from a normal reply to the next quiet poll. This delay
excludes wire time and the simulated radio's sampling interval.

| Profile | Model | MCU TX / RX | Version | BLE product | Poll delay |
| --- | --- | --- | --- | ---: | ---: |
| [3C](../../boards/purifier/mb4-board.md) | `zhimi.airpurifier.mb4` | USART1 PB6 / PB7 | 0006 | 2819 | 140 ms |
| [3C revision A](../../boards/purifier/mb4a-board.md) | `zhimi.airp.mb4a` | USART1 PB6 / PB7 | 0012 | 4692 | 180 ms |
| [4 Lite](../../boards/purifier/rmb1-board.md) | `zhimi.airp.rmb1` | USART2 PA2 / PA3 | 0058 | 5251 | 200 ms |

The [telemetry policy](../../../mcu/apps/purifier/src/miio/numeric/telemetry.rs) preserves
the factory report order. Both 3C profiles ask for a MAC, request `time`
every 30 seconds, send changes offline and repeat the initial cloud snapshot.
Only mb4a asks for the country. A contact opening reports OFF before
event `9:3`. 4 Lite polls before announcing its model and requests the
country without the MAC. It suppresses factory changes and events offline.
Online it sends one snapshot, reports filter use separately after start
and sends `9:3` before OFF. The contact stops the motor independently.

The [numeric parser](../../../mcu/crates/miot-session/src/numeric.rs) stages
up to 32 writes in order. A valid batch applies accepted items even if
another item is refused. If the full reply would overflow, the batch has
no effect. For either a malformed request or an oversized result it sends
`error "command error" -5001`. The same error rejects `down update_fw`.
The [segment scenarios](../../../sim/cortexsim/tests/segmented/radio.rs) check
these exchanges with a synthetic peer.

## Reports and events

The following rules apply to the five OLED profiles.

- A factory radio receives [product-specific packets](../../../mcu/crates/miio-device/src/device/factory/packets.rs).
  Boot, cloud synchronization, power transitions and sensor warm-up have
  separate schedules. A filter refresh can repeat an unchanged value.
  Smartmi includes the gas index in its cloud snapshot. Sampling the gas
  sensor alone does not trigger a new frame. GET still reads the latest value.
- Each packet requires its own acknowledgement. An explicit `error` defers
  retries by 5 s. A missing reply leaves a factory packet pending. A
  superseding power transition cancels the previous power sequence.
- After a successful `91:1` probe, the host receives the available fields in
  the product's [report list](../../../mcu/crates/miio-device/src/profile.rs),
  then deltas relative to the last acknowledged report. A timeout invalidates
  this baseline. The [3H profile](../../../mcu/products/purifier/mb3/protocol.rs)
  keeps measured RPM, target RPM and door state readable by GET but leaves
  all three out of `properties_changed`. The [4 and 4 Pro](../../../mcu/products/purifier/protocol.rs)
  report all three. Of these fields, Elite and Smartmi report measured RPM only.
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
  three sends per event. The product selects the [event numbers](properties.md#actions-and-events).
  A short contact pulse can be retained even if the contact has closed by
  the time the link samples it.
- The [3H panel](../../apps/purifier/controls.md#3h) can request `restore` for network reset
  or factory reset. The MCU sends it up to three times until acknowledged.

## Service 91

A GET reply containing `91:1` arms extension notifications and, on OLED
profiles, panel commissioning. A probe that did not fit in the reply
cannot open a session. Send the probe separately after reconnecting.
The [segment profiles](../service-91/README.md#segment-panel-profiles) append
available extension fields to their numeric report plan. The probe leaves
their ordinary polling delays unchanged. On OLED the MCU sends extension
changes in their own `properties_changed` lines,
spaced by at least 200 ms. After 3 s without a poll reply an armed OLED
link disarms and restarts identification. `HostLink::check_host_session`
dismisses pairing and Identify feedback even if the host never probed.
Either display request may be consumed first. Direct reads and writes are handled even
when unsolicited extension traffic is disabled. [Cooperative Auto](../service-91/external-air.md)
requires a probe and a separate private session on both links.

See [the applicability table](../service-91/README.md#applicability) for the
fault mask, particle sensor fields, pairing, identify, [Auto curves](../../apps/purifier/auto-curve.md)
and conditional writes. The presence of a shared parser alone does not
guarantee a sensor reading or a board output.

## Application integration

For buffered links, the application passes the product's `BufferedModel`
to [`HostLink::new`](../../../mcu/crates/link-service/src/host_link.rs).
The selected [profile](../../../mcu/products/purifier/wire.rs) determines startup, bindings,
report order and quiet properties. Both [execution adapters](../../architecture/execution.md) use
[Cycle::step](../../../mcu/crates/purifier-runtime/src/cycle.rs). On the five OLED models the [control task](../../../mcu/apps/purifier/src/runtime/control.rs)
combines the [buffered control inputs](../../../mcu/crates/purifier-runtime/src/buffered.rs),
[panel](../../apps/purifier/controls.md) requests and supervisor observations.
It holds demand at zero until [settings](../../drivers/storage/eeprom.md) are settled.
The [polling adapter](../../../mcu/apps/purifier/src/polling/mod.rs) delivers readings as they arrive.
Each [transmission](../../../mcu/crates/miio-device/src/device/send.rs) starts a
peer wait. The buffered adapter services one outgoing line per pass and
returns to input after the write or its 60 ms deadline. A failed write
also backs off for 10 ms. [Slow-host scenarios](../../../sim/cortexsim/tests/key_sampling.rs)
cover rear-button bursts, a particle frame and contact cutoff on 3H.
They exercise a slow transmitter. They do not establish that the 32-entry
key queue can absorb an arbitrary burst.

The curve, ramp and motor supervisor use nominal RPM on all profiles.
The [curve record](../../../mcu/crates/link-service/src/curve_state.rs)
keeps that precision in both target and ramp on the wire.

`FwVersion::running` supplies the workspace version and build identifier compiled
into the application on every profile. The [slot metadata test](../../../sim/cortexsim/tests/update/slot_flag.rs)
checks that a different package version cannot override `91:5`.

## MCU update hold

On OLED boards `down update_fw` suppresses further application traffic and requests zero
motor demand. The [application](../../../mcu/apps/purifier/src/runtime/update.rs)
selects the receiver. On **3H**, the application
silences the buzzer and waits for standstill or the 1 s stop deadline.
It allows up to 60 ms for the UART to drain, waits 5 ms and checks
standstill and the deadline again before [update entry](../../firmware/update-entry.md).
The [stock bootloader](../../firmware/bootloaders.md) handles the transfer. After
restart the host can read `91:4` and `91:5` to compare length, CRC and version.

**4, 4 Pro and Smartmi** [hand over to their loader](../../firmware/update-entry.md#4-4-pro-and-smartmi).
**Elite** [takes the file itself](../../firmware/update-entry.md#elite). The independent
[host update screen](../../apps/purifier/oled.md#update-progress) does not initiate an MCU update.

## Tests

[Device tests](../../../mcu/crates/miio-device/tests/) exercise parsing, deadlines
and acknowledgment handling. [HostLink tests](../../../mcu/crates/link-service/tests/)
exercise controller effects and service 91. The [link suite](../../../sim/cortexsim/tests/link.rs) shares startup,
[host loss and noisy-link scenarios](../../../sim/cortexsim/tests/link/host_commands.rs)
across all five OLED boards. The [transfer image scenarios](../../../sim/cortexsim/tests/link/start_and_link.rs)
add profile-specific settings and transfer checks.
