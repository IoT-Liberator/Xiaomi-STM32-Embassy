# MCU link service

The thread-mode link task owns the controller, UART1 and the sans-I/O MIIO front
(`link_service::Front` over `miio_device::Device`). The interrupt-executor motor supervisor reads
`DEMAND_HZ` and writes `SUP_STATUS`. These atomics are the only coupling; the supervisor never waits
for the link or its locks. Requests go through `Supervisor::request`, which clamps and rate-limits
motor changes. The door and stall interlocks remain authoritative when the host is silent.

The link speaks the stock MIIO grammar of v17 ([MIIO_PARITY.md](MIIO_PARITY.md)) to any ESP32, and
service 91 ([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md)) to a host that probed it. There is no other
protocol: the earlier binary link was removed on 2026-12-09.

## Stock MIIO

- Identity lines at start (`model`, `ble_config`, `mcu_version`), each until its `ok`.
- `get_down` every 200 ms; the answer is a `down` line: `get_properties`, `set_properties`,
  `action`, `update_fw`, `none` and the stock query verbs.
- `properties_changed` with the reported stock set whenever one of its values changes. A report the
  host answers with `error` (or not at all) waits 5 s (`REPORT_RETRY_MS`) before the next one.
  Values outside the stock ranges (an erased EEPROM word, a counter above `i32::MAX`, 10:10 = 15) are
  left out of reports and read as -4004: a host refuses the whole line for one of them.
- Events 9:1 (filter spent) and 9:2 (door opened while on), three sends at most. A door already
  open when the host comes up is no opening.
- Writes are requests: range checked, then applied through the controller (`settle`); the supervisor
  still clamps and rate-limits.

## Service 91

- The host probes with `get_properties 91 1`; the answer `1` arms service 91. Nothing of service 91
  goes out before. A host silent for 3 s (`PEER_LOST_MS`, no answer to `get_down`) disarms it; the
  pairing code is hidden then.
- While armed: 91:3 (fault mask), 91:10/91:11 (PM1.0/PM10) and 91:30 (curve, when active) go out on a
  `properties_changed` line of their own, only the values that changed, never closer than 200 ms.
  3:6 then carries PM2.5 up to 1000 instead of 600.
- 91:20 shows and hides the pairing code (`link_service::qr::parse`; malformed values are -4005).
- 91:31–91:33 are the curve writes ([AUTO_CURVE.md](AUTO_CURVE.md) §5).
- The panel's pairing gesture sends `event_occured 91 1` to an armed host (three sends, one second
  apart); `error` shows the refusal on the panel. To a host that did not probe, the same gesture
  sends the stock `restore`. The panel factory reset always sends `restore`.

The fault mask (91:3): bit 0 stall backoff, 1 latched, 2 PM sensor (no valid frame for
`PM_STALE_MS`), 3 T/RH sensor, 5 storage (`Nvm`: the settings EEPROM is unreadable or not recognised,
[DRIVER_EEPROM.md](DRIVER_EEPROM.md)). The supervisor publishes its levels with a flag per level that
is set when the level becomes asserted and cleared when the link task takes it
(`link_service::status_word`), so a door opened and closed again between two polls is still seen.

## Firmware update hand-over

The only update path is the stock one: the host answers a poll with `down update_fw`. The
application says nothing more (the stock bootloader answers the sender), demands 0 Hz, and hands
over when the fan stands still (no tach pulse for the quiet time) or after
`MIIO_UPDATE_STOP_MAX_MS` (1 s) at most (`Front::handover_due`). The entry writes the stock flag byte
and resets ([UPDATE_ENTRY.md](UPDATE_ENTRY.md)). The panel is silenced during the hold. 91:4
(`"len,crc8hex"` of the running image, when the stock header describes it) and 91:5 (version) let
the host check the result after the restart.

## Other duties

Every speed table frequency must fit the validated motor range; a mismatch or unknown motor
parameters disables demand. UART read and write errors back off for 10 ms in thread mode; read
errors are counted and logged at powers of two. Loss of the TIM4 tick closes the fan clock gate
within the deadline; see [SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md). The supervisor uses the
TIM4 one-pulse timer compare interrupt, 5 ms after each feed, independent of the shared Embassy alarm
queue. Its executor runs on SPI4 at P6; link timing remains on thread-mode timers.

All speed values and curves are simulation PLACEHOLDERs until the bench data exists.

## Tests

- Host: `miio-device/tests` (lines, device, ext16) and `link-service/tests` (front, scanner, ext16).
- Renode: every suite drives the MCU through `sim/renode/tests/MiioHost.py`, which answers as the
  ESP32 does; `link.robot` covers the identity, the probe, the request rules and host loss.
