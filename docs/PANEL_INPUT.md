# Front-panel actions

[Button and touch drivers](DRIVER_BUTTON.md) convert the board signals into
presses or a key mask. The [controller](../mcu/crates/purifier-core/src/panel.rs)
supplies two shared cycles.

- Brightness cycles Bright → Dim → Off → Bright.
- Mode cycles Sleep → level 1 → level 2 → level 3 → Favorite → Auto → Sleep.
  Smartmi omits the three manual levels.

Settings changes reach the host through [MIIO properties](MIIO_PARITY.md).
Commissioning uses [service 91](MIIO_EXTENSIONS.md#6-panel-requests). The host
does not receive every key press. [UI layers](UI_OLED.md) determine what
appears on the display.

## 3H

[Panel::dispatch](../mcu/crates/ui-3h/src/input.rs) consumes timestamped
touch and back-button edges, then advances the hold and confirmation timers.
The [OLED task](../mcu/apps/app-3h/src/oled.rs) sends effects to
[apply_panel](../mcu/apps/app-3h/src/control.rs) through the eight-entry
`PANEL_EFFECTS` queue. An incoming effect is dropped if the queue is full.
The gesture engine works during display recovery.

| Gesture | Result |
|---|---|
| Touch, release before 1 s | Advance the mode when powered and awake |
| Touch, release after at least 3 s | Toggle power |
| Back, release before 1 s | Cycle brightness |
| Back, release from 3 s to under 6 s | Toggle key sounds |
| Back, release from 6 s to under 10 s | Request a pairing code if service 91 is armed. Otherwise cycle brightness |
| Both keys, release from 5 s to under 15 s | Clear child lock if set. Request commissioning if armed, otherwise send `restore` |
| Both keys, hold for 15 s | Restore default settings and request `restore` without waiting for release |
| Door open, back held at least 5 s, then released | Offer filter reset |
| Latched fault, door closed, touch held at least 3 s, then released | Offer fan restart |

The [animated examples](UI_GALLERY.md#animated-gestures) show when to release
each key. The hold ring starts at 1 s for a single key. Releasing before the action
threshold cancels the gesture. Holding back for 10 s cancels the code request
on an armed link. With a plain MIIO host, back releases from 6 s onward cycle
brightness. A second key starts the combination timer while the first key
still has a pending action. Both keys must stay down for 5 s. A [chirp](DRIVER_BUZZER.md)
and countdown indicate the factory reset threshold is approaching.

A short touch first wakes a dark or idle-dimmed screen. When already awake,
it dismisses a notice or switches between the QR and manual code pages before
considering a mode change. The main screen stays dark with power off.
A locked short touch that reaches the lock check shows a notice and requests
the lock event. Child lock blocks normal changes but allows the two-key
combination and the fan restart prompt. A door or fault blocks ordinary
settings changes and pairing. The update screen suppresses gestures.

Confirm filter reset or fan restart with a touch within 5 s. Back or expiry
cancels the prompt. Filter reset restarts the usage account and requests
updates to the [filter tag](DRIVER_RFID.md) and [EEPROM](DRIVER_EEPROM.md).
Fan restart requests a latch clear from the [supervisor](SUPERVISOR.md).
Other inhibits continue to apply. Factory reset uses the normal settings
persistence path and does not schedule an MCU reboot.

## Elite, 4 and 4 Pro

The [Controls](../mcu/crates/panel-service/src/controls.rs) state machine
waits for all keys to be released after startup or an overlap. It accepts a
single key at a time. A hold fires once when sampled at or beyond its threshold,
including on release. The following actions describe the emulator application.

| Key | Tap | Elite hold | 4 and 4 Pro hold |
|---|---|---|---|
| Power | Toggle power | None | None |
| Mode | Advance the mode | Toggle child lock at 7001 ms | Toggle child lock at 7000 ms |
| Plasma, Elite only | Toggle the simulated setting | None | — |
| Rear | Cycle brightness | Request pairing at 7001 ms | Request pairing at 7000 ms |

Elite accepts taps lasting 21–499 ms. The 4 family requires at least 30 ms
and checks holds first. A pairing hold switches pages if a code is already
visible. Otherwise it asks the host to open commissioning. A failed request
shows the controller-slot notice. There is no fallback to `restore` here.
The plasma setting does not drive a physical output.

## Smartmi

The front key starts the unit when off or advances the mode when on. A tap
lasts 50–1999 ms. Holding for at least 2000 ms switches power off. The rear
key cycles brightness on release after 50–4999 ms.

The serial sensor supplies [validated IDs](DRIVER_BUTTON.md) independently
of the keys. The application enables this path when gestures are enabled and
the link is outside update hold. The control handler also requires power on.

| ID | Effect |
|---|---|
| 1 | Clear feedback and return to the main reading |
| 2 | Show filter life if supplied. The simulator currently shows the unavailable notice |
| 3 | Advance the mode |
| 4 | Reverse the mode cycle |
| 5 | Switch off after eight consecutive validated ID 5 observations |

IDs 1–4 clear the repeat count. Disabling gestures clears it too. Incomplete
frames do not generate observations.

## Shared rules for the four simulated boards

Child lock blocks all local actions except the mode-key lock toggle where
available. A blocked action requests the profile's lock event and shows a
notice. The [shared notice](../mcu/crates/ui/src/ui.rs) says “Hold both 5 s
to unlock”. That instruction applies only to 3H. On Elite, 4 and 4 Pro
hold Mode as specified above. On Smartmi clear `7:1` from the host.

With power off, power, lock and pairing actions remain available where mapped. The application skips key samples during MCU update hold.
[ProductPanel::feedback](../mcu/crates/panel-service/src/product.rs) shows
the result of an action that `Controls` has already applied.

See the [3H gesture tests](../mcu/crates/ui-3h/tests/input.rs), [3H input
simulation](../sim/cortexsim/tests/input.rs) and [product panel tests](../mcu/crates/panel-service/tests/products.rs).
