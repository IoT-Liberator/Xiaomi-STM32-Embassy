# MIIO parity with the stock v17 MCU

What the Rust firmware answers on the stock MIIO UART, compared with the stock v17 application.
It matters when our STM32 runs next to the **stock** ESP32 (Xiaomi firmware, Mi Home cloud): that
ESP32 relays every cloud request as a `down` line and expects the v17 grammar and codes.

Sources: the v17 command, SET and ACTION tables recovered from the initialised RAM image
(`Exports/stm32fw/analysis/uart-independent/UART_EVIDENTA.md`, local only), the v17 property
call inventory (`evidence/property-calls.json` there), the v17 disassembly for events, and the
stock ESP32 side in [STOCK_UART_CONTRACT.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/STOCK_UART_CONTRACT.md). Property names are the
public `zhimi.airpurifier.mb3` schema ([MB3_MIOT_RESEARCH_PROFILE.json](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MB3_MIOT_RESEARCH_PROFILE.json)).
Code: `crates/miio-device` (wire), `crates/link-service/src/front.rs` and `stock.rs` (values and
effects), `apps/app-3h/src/nv.rs` and `control.rs` (EEPROM).

## Lines

| Line | v17 | Ours |
|---|---|---|
| `model`, `ble_config set 1182 <ver>`, `mcu_version <ver>` at start | yes | yes |
| `get_down` poll | yes | yes, every 200 ms |
| `down get_properties` / `set_properties`, up to 32 properties | yes (loop limit 32, 300-byte result) | yes, 32; entries that do not fit the 515-byte line are left out and keep the ESP32's -4004 |
| `down action S A` | 8:1, 8:2 | 8:1, 8:2 |
| `down MIIO_model_req`, `down MIIO_mcu_version_req` | resend that line | resend that line only |
| `down MIIO_net_change <state>` | yes | yes, including `stop`; extension `updating <0-100>` for the update bar ([UI_OLED.md](UI_OLED.md#update-progress)) |
| `down update_fw` | stock bootloader hand-over | same |
| unknown `down <kind>` | `error "command error" -5001` | same |
| `properties_changed` | per change, many call sites | the 20 properties marked N below, all in one line whenever one changes |
| `event_occured S E` | 9:1, 9:2, 8:1 | same |
| `restore` | two-key network reset | same |
| `net`, `time posix` queries | yes (UI clock) | yes: `net` once per entry, `time posix` hourly (every minute while the answer is 0), both between polls from 5 s after the entry; the time is kept, not shown |

## Result codes

| Code | v17 use | Ours |
|---:|---|---|
| 0 | accepted / value follows | same |
| -4001 | GET: not in the property list | property we do not list |
| -4002 | SET: listed with no handler (3:6) | 3:6 |
| -4003 | SET/ACTION: id not handled | SET or action id we do not handle |
| -4002 | SET 9:2 without a filter tag | same |
| -4004 | GET/handler: generic failure, blocking state | GET of a listed property with no value now (no sensor reading, no recognised EEPROM); action the controller refused; SET of an EEPROM-backed property without a recognised EEPROM |
| -4005 | SET: value refused | SET value refused (type, range, or the controller said no) |

## Properties

R = GET answers a value, W = SET applies it, N = in `properties_changed`, E = kept in the EEPROM
(written on change, read back at start, v17 slot in brackets). Formats are v17's: `%d`, quoted
strings where shown.

| Id | Name | v17 | Ours |
|---|---|---|---|
| 2:1 | fault | R N | R N |
| 2:2 | on | R W N E | R W N E (`0x3F`) |
| 2:4 | fan level 1–3 | R W N E | R W N E (mode word `0x00`) |
| 2:5 | mode 0–3 | R W N E | R W N E (`0x00`: 0 Auto, 1 Sleep, 2/4/5 level 3/2/1, 6 Favorite) |
| 3:6 | PM2.5 | R N, SET -4002 | same |
| 3:7, 3:8 | humidity, temperature | R N | R N |
| 4:3, 4:5 | filter life %, filter hours | R N | R N |
| 5:1 | buzzer | R W N E | R W N E (`0x1D`) |
| 6:1 | brightness, 0 brightest … 2 off | R W N E | R W N E (`0x1C`) |
| 6:6 | display on | R W | R W: off keeps the brightness, on gives it back |
| 7:1 | child lock | R W N E | R W N E (`0x43`) |
| 9:1 | filter lifetime 2000–6000 h | R W E | R W E (`0x69`); the filter life follows at once |
| 9:2 | filter use, h | R W | R W: 0…lifetime, -4002 without a tag; saved to the EEPROM and the tag |
| 10:1–10:7 | speeds, rpm: 10:1/10:4 Auto steps, 10:2/10:3/10:5 level 3/2/1, 10:6 sleep, 10:7 favorite | R, W 10:2/3/5/6/7 (300–2200) E | same (`0x4A…0x45`, `0x4B`); the speed table is rebuilt at once |
| 10:8 | motor speed | R, W (direct motor write) | R measured rpm; W 300–2200 rpm runs the fan at that speed until the next power or mode change |
| 10:9 | motor set speed | R | R (target rpm) |
| 10:10 | favorite 0–14, 15 = favorite speed not in the list | R W N E | R W N E (as `0x4B`); never 15: the hosts refuse it with the whole report, so the controller's favorite level stands in |
| 12:1 | use time, s | R N E | R N E (`0x0C`, +300 per 300 running s); counters above 2147483647 (an erased cell) are not reported, as for 9:x, 13:1–13:3 and 15:9 |
| 13:1 | purified volume | R N E | R N E (`0x5A`, + 300 s × CADR of the speed / 3600) |
| 13:2, 13:3 | AQI mean, sample count | R E | R E (`0x5B`, `0x5C`, a PM2.5 sample per 300 running s) |
| 13:4 | AQI band limits `"35,75,115,150,250"` | R | R |
| 13:5 | sensor `"ready"` / `"waiting"` | R | R (`waiting` without a reading) |
| 13:6 | AQI "good" limit, 36–114 | R W N E | R W N E (`0x71`); Auto bands, wear and LEDs follow; a stored value outside 36–114 is not reported |
| 13:7, 13:8 | sensor waiting flag, AQI band 0–5 | R | R |
| 13:9 | AQI heartbeat | R W | R W (0–65534, stored) |
| 14:1 | tag UID `"%x:…"` last byte first | R N | R N |
| 14:2–14:5 | tag pages 4–7 `"%x:%x:%x:%x"` | R (`"0:0:0:0"` before a tag) | same |
| 15:1 | app extra | R W E | R W E (`0x0D`) |
| 15:2, 15:11 | country | R, W 15:11 E | same (`0x53`) |
| 15:3 | slave channel | R | R (0) |
| 15:4 | cola `"%s%s"` | R W E | R W E (`0x54`, `0x55`): the first 32 bytes of the quoted string, zero-filled |
| 15:5 | door | R | R (`true` = open) |
| 15:6 | reboot cause | R | R from the reset flags: 0 power-on or pin, 1 software, 3 watchdog |
| 15:8 | hardware version | R E | R (`0x57`) |
| 15:9 | I²C error count | R N E | R N E (`0x74`, +1 per T/RH bus failure, once until the sensor answers again) |
| 15:10 | manual level | R N | R N (same as 2:4) |
| 15:12 | temperature unit 0/1 | R W N E | R W N E (`0x77`), taken only while the country is 1; a stored value other than 0/1 is not reported |

EEPROM writes follow EEPROM_LAYOUT §7: one page write per word, read back, only into a recognised
image (the owner backs the units up over SWD; the firmware does not wait for a host backup). Values v17 would not have stored (a speed outside 300–2200 rpm, a mode word
it does not use) are not applied, and are only rewritten when the setting changes.

## Actions and events

- Action 8:1 toggles power; 8:2 steps the mode as the touch key does (Sleep → L1 → L2 → L3 →
  Favorite → Auto). The schema's 4:1 (reset filter) is not in the v17 table: -4003 on both.
- Event 9:2 (filter door opened) when the door opens while the purifier is on (v17
  `0x0800E19C`). Event 9:1 (filter end of life) when the filter life reaches 0 (v17 keys at `0x0800F730`,
  `0x0800FB34`). Each is sent up to three times until the ESP32 answers `ok`; four can wait.
- Event 8:1 (child-lock trigger) on each short touch while the child lock is on.

## Differences that remain

- 15:3 (slave channel) answers 0: v17's source for it is not known.
- 15:6 cannot tell an update restart (2) from another software reset (1).
- v17 may send event 8:1 only after several locked touches; here every locked short touch sends it.
