# Front-panel input

Code: `mcu/crates/ui-3h/src/input.rs` (`Panel`, host-tested), the key drivers in
`app-3h/src/button.rs` and `app-3h/src/touch.rs`, the panel loop in `app-3h/src/oled.rs`, the
effects in `app-3h/src/control.rs` (`apply_panel`). Screens: [UI_OLED.md](UI_OLED.md). Behaviour
follows the input specification.

## Keys

| Key | Number | Source |
|---|---|---|
| Touch (T) | 0 | controller on I2C3, status register bit 0, PC7 interrupt |
| Back button (S) | 1 | PC12, active low, polled every 10 ms, 30 ms debounce |
| Filter door (U) | – | the supervisor's door input |

The host is not told about presses (MIIO_EXTENSIONS.md: no button events). A short release is a
`Press`, a key held past 1.5 s (back) or 2 s (touch) a `LongPress`; the gestures below use the
edges, and the simulation build counts both (`SIM_KEY_EVENTS`).

## Gestures

Stock gestures keep the stock durations and effects; the feedback on screen is new. New
gestures exist only for new actions.

| # | Gesture | Action | Feedback | Confirm |
|---|---|---|---|---|
| 1 | T short | next mode, Sleep → 1 → 2 → 3 → Favorite → Auto → Sleep | mode list | no |
| 2 | T held 3 s, release | power on / off | ring | no |
| 3 | S short | brightness bright → dim → off → bright | brightness list | no |
| 4 | S held 3–6 s, release | sound on / off | ring | no |
| 5 | S held 6–10 s, release | Matter code (extended host only; to a stock host the release changes brightness, as v17) | ring | no |
| 6 | T + S 5 s, release | pairing to an extended host, `restore` to a stock one | beep at 5 s, ring | no |
| 7 | as 6 with the child lock on | the same, and the child lock comes off | ring | no |
| 8 | T + S 15 s | factory reset, without waiting for the release | countdown from 5 s | no |
| 9 | door open, S held 5 s, release | filter life back to 100 % | ring | tap within 5 s |
| 10 | fault screen, door closed, T held 3 s, release | clear the motor fault latch | ring | tap within 5 s |

- A release before 1 s is a short press. From 1 s the ring is up; a release before the ring is
  full shows "Cancelled" and does nothing. S held past 10 s with an extended host is cancelled.
- The second key pressed while the first is held, before the first did anything, starts the
  combination (stock). A release in the first 5 s cancels it.
- A short touch on a dark or idle-dimmed screen only wakes it; on a notice it closes the notice;
  on the pairing screen it turns between the QR and the large code. Powered off, a short touch
  does nothing and the screen stays dark; holding it shows the power-on ring.
- Refusals: the child lock refuses everything but 7, 8 and 10 (notice 2 s). A latched fault
  allows 8 and 10, an open door 8 and 9. During an update every input is ignored.
- Each press chirps when key sounds are on.

## Effects

| Effect | extended host (probed service 91) | stock host |
|---|---|---|
| mode, power, brightness, sound | settings, reported in the properties | the same |
| pairing, Matter code | `event_occured 91 1`, three sends at most; `error` from the host shows "no controller slot" | – |
| network reset | – | `restore`, up to 3 sends until `ok` |
| factory reset | settings to defaults in RAM, `restore` | the same |
| filter reset | filter account restarts at 0 h, reported in 4:3 and 4:5; zero written to the filter tag at once ([DRIVER_RFID.md](DRIVER_RFID.md)) and to the EEPROM | the same |
| fan restart | `clear_fault` at the supervisor's next step (only a latched fault clears; door and other inhibits stay) | the same |

The settings a factory reset restores are written to the EEPROM as any change is (`app-3h/src/control.rs`).
The filter reset is saved on the filter tag and in the EEPROM (`FILTER_USE`). Stock also restarts the MCU 3 s
after a factory reset; we do not.

## Tests

- `cargo test -p ui-3h --test input`: one test per row, cancels, refusals, wake, notices, update.
- `miio-device`: `restore` after identification, retries, give-up.
- Renode `input.robot`: rows 1–4, 6–9 through the MIIO properties and `event_occured 91 1`, the
  refused touch under the child lock, and `restore` to a host that never probed service 91.
- `miio-device` / `link-service` `ext16.rs`: the commissioning event with `ok` and `error`, three
  sends at most. Row 10 needs a latched stall and is covered by the host tests only.
