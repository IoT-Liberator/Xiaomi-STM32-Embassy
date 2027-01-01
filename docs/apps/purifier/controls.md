# Front-panel actions

[Button and touch drivers](../../drivers/inputs/buttons.md) convert the board signals into
presses or a key mask. The [controller](../../../mcu/crates/purifier-core/src/panel.rs)
supplies two shared cycles.

- Brightness cycles Bright → Dim → Off → Bright.
- Mode cycles Sleep → level 1 → level 2 → level 3 → Favorite → Auto → Sleep.
  Smartmi, 3C and 4 Lite omit the three manual levels.

Settings changes reach the host through [MIIO properties](../../protocols/miio/properties.md).
On OLED boards commissioning uses [service 91](../../protocols/service-91/README.md#6-panel-requests). The host
does not receive every key press. [UI layers](oled.md) determine what
appears on the display.

All eight board profiles use the same [press clock](../../../mcu/crates/purifier-core/src/panel/tracker.rs)
and [setting actions](../../../mcu/crates/purifier-core/src/panel/effect.rs). The
segment boards track two independent keys. The OLED
[key layouts](../../../mcu/crates/ui/src/keys/layout.rs) also designate a pair.
The second press starts its timer. Releasing either member ends the pair
and suppresses further taps until all keys are up.

On every OLED, [input tasks](../../../mcu/apps/purifier/src/ui/keys.rs) timestamp
samples before queuing them. The [control task](../../../mcu/apps/purifier/src/runtime/control.rs)
passes them in order to [ProductPanel::input](../../../mcu/crates/ui/src/panel/product.rs).
[Controls::sample_with_display](../../../mcu/crates/ui/src/keys/panel.rs) resolves a gesture
against the current lock, contacts, fault and host. Settings, host requests
and [device effects](../../../mcu/apps/purifier/src/ui/effects.rs) take effect
before the next sample. An ordinary local action cancels
[external source inspection](../../protocols/service-91/external-air.md) while still performing its
usual action. The [display task](../../../mcu/apps/purifier/src/ui/display.rs)
can skip a picture during a slow transfer or recovery. It never consumes keys.

## 3C and 4 Lite

The product chooses a [key layout](../../../mcu/products/purifier/segment_keys.rs)
and a [display map](../../../mcu/products/purifier/segments.rs) independently.
The [3C](../../../mcu/boards/purifier/three_c.rs) and
[4 Lite](../../../mcu/boards/purifier/rmb1_board.rs) schematics identify the
physical buttons. The scanner times each input separately. An accepted
action goes to the [sound policy](../../../mcu/apps/purifier/src/power_and_tone.rs)
even when the user has muted the buzzer.

The [segment key scanner](../../../mcu/apps/purifier/src/segment_keys.rs) accepts
taps on release at 30–1,999 ms. A contact opening cancels a
held key. A latched motor fault requires a new local Power tap with the
contact closed and the keys unlocked. The modes cycle Auto → Sleep →
Favorite → Auto. The [digits](../../../mcu/apps/purifier/src/segment_display.rs)
show local PM2.5 and, on 4 Lite, local temperature and humidity.

The renderer produces 14 bytes of RAM, an enable bit and an intensity code.
On 3C the three PM digits occupy columns of the seven even bytes and the
cloud indicator has its own bit. On 4 Lite the digits occupy whole bytes
in descending address order. Blanking disables the 3C controller and leaves
the 4 Lite controller enabled with cleared RAM. The
[GPIO serializer](../../../mcu/apps/purifier/src/runtime/cooperative/display.rs)
only handles framing and bit order. The
[substitution tests](../../../mcu/apps/purifier/tests/segmented/panel.rs)
exercise both maps over either link.

| Board | Power | Second key | Lock |
| --- | --- | --- | --- |
| [3C mb4](../../boards/purifier/mb4-board.md) | Tap to start or advance mode. Hold at least 2 s and release to stop. | Brightness cycles 8 → 3 → 0 → 8. | Radio `8:1`, cleared on restart |
| [3C mb4a](../../boards/purifier/mb4a-board.md) | Tap to toggle power. | Tap Mode while on to advance. | Hold Mode at least 5 s and release to toggle. Cleared on restart. |
| [4 Lite](../../boards/purifier/rmb1-board.md) | Tap to toggle power. | With the unit on and brightness zero, the first Mode tap wakes the digits without changing the saved brightness. The next tap advances the mode. | Enable via radio `8:1`. Hold Mode for 7 s to unlock. |

On 4 Lite, [unlocking](../../../sim/cortexsim/tests/segmented/panel.rs) takes
effect while Mode is still down. Release has no further effect. Power,
mode and any motor fault latch stay unchanged. Opening the contact or
pressing Power during the hold [cancels the gesture](../../../mcu/apps/purifier/tests/segmented/controls.rs).
Start a new hold with Mode alone. The
[Xiaomi FAQ, Product Usage Q4](https://www.mi.com/global/support/faq/details/KA-691592/)
describes the gesture. The rear display button used by the original
filter and Wi-Fi reset gestures has no confirmed pin. The candidate also
omits the original Power and Mode factory reset combination.

An accepted key plays the [100 ms tone](../../../mcu/products/purifier/tone.rs)
if sounds are enabled. [Identify](../../../sim/cortexsim/tests/segmented/panel.rs)
at `91:21` plays that tone once regardless of key sound preference. Three
dashes alternate with a blank display every 500 ms for 1–600 seconds.
An open contact or latched stall suppresses the pattern. Zero cancels
Identify, as does 3 s of host silence. Identify can light the digits
with power off and leaves the motor stopped.

## 3H

The [touch controller](../../../mcu/apps/purifier/src/ui/keys/touch.rs) reports
edges. The [back button](../../../mcu/apps/purifier/src/ui/keys/button.rs) also
advances the hold and confirmation timers between edges.

| Gesture | Result |
|---|---|
| Touch, release before 1 s | Advance the mode when powered and awake |
| Touch, release after at least 3 s | Toggle power |
| Back, release before 1 s | Cycle brightness |
| Back, release from 3 s to under 6 s | Toggle key sounds |
| Back, release from 6 s to under 10 s | Request a pairing code from an extended host. Otherwise cycle brightness |
| Both keys, release from 5 s to under 15 s | Clear child lock if set. Request commissioning from an extended host. An [original host](#two-keys) gets `restore`, one that is not known yet nothing. The ring says which |
| Both keys, hold for 15 s | Restore default settings and request `restore` without waiting for release |
| Door open, back held at least 5 s, then released | Offer filter reset |
| Latched fault, door closed, touch held at least 3 s, then released | Offer fan restart |

The [animated examples](../../gallery/walkthrough/README.md#animated-gestures) show when to release
each key. The hold ring starts at 1 s for a single key. Releasing before the action
threshold cancels the gesture. Holding back for 10 s cancels the code request
with an extended host. With any other host, back releases from 6 s onward cycle
brightness. A second key starts the combination timer while the first key
still has a pending action. Both keys must stay down for 5 s. A [chirp](../../drivers/inputs/buzzer.md)
and countdown indicate the factory reset threshold is approaching.

A short touch first wakes a dark or idle-dimmed screen. When already awake,
it dismisses a notice or switches between the QR and manual code pages before
considering a mode change. The main screen stays dark with power off.
A locked short touch that reaches the lock check shows a notice and requests
the lock event. Child lock blocks normal changes but allows the two-key
combination and the fan restart prompt. A door or fault blocks ordinary
settings changes and pairing. The update screen suppresses gestures.

[Releasing the held key](../../../mcu/crates/ui/src/keys/panel/release.rs) opens
the prompt. [The next press](../../../mcu/crates/ui/src/keys/panel.rs) confirms
it only for Touch, strictly before 5 s have elapsed. Back or expiry cancels
the prompt. The [gesture tests](../../../mcu/crates/ui/tests/gestures.rs) compare
4,999 ms and 5,000 ms without a timer tick between release and confirmation.

The reset prompt shows the resulting [local account](filter-life.md)
or an unavailable reading when the account could not be reset. With the
door open, only a usable [EEPROM mirror](../../drivers/storage/eeprom.md) can be reset.
Closing the door requires a fresh [tag scan](../../drivers/storage/rfid.md). A higher
count on the same tag then wins. A reset cannot authorize a future tag
write across a door opening.
Fan restart requests a latch clear from the [supervisor](motor-supervision.md).
Other inhibits continue to apply. A factory reset switches the unit off, as
the original firmware does. It uses the normal settings persistence path and
does not schedule an MCU reboot.

## Elite, 4 and 4 Pro

The [Controls](../../../mcu/crates/ui/src/keys/panel.rs) state machine
waits for all keys to be released after startup or an overlap. It accepts a
single key at a time. A hold fires once when sampled at or beyond its threshold,
including on release.

| Key | Tap | Elite hold | 4 and 4 Pro hold |
|---|---|---|---|
| Power | Toggle power | None | None |
| Mode | Advance the mode | Toggle child lock at 7001 ms | Toggle child lock at 7000 ms |
| Plasma, Elite only | Toggle the [plasma stage](../../protocols/miio/properties.md#ionizer-plasma-and-uv) | None | — |
| Rear | Cycle brightness | Pairing or network reset at 7001 ms | Pairing or network reset at 7000 ms |

From 1 s on a hold shows its ring with the action inside. Releasing early removes
it.

Elite accepts taps lasting 21–499 ms. The 4 family requires at least 30 ms
and checks holds first. A pairing hold switches pages if a code is already
visible. Otherwise it asks a host with the extension to open commissioning. A
failed request shows the controller-slot notice.

An original host receives `restore` to forget its network. The ring shows
that action. The companion interprets `restore` as a factory reset, so the
controller [recognizes an original host](../../../mcu/crates/miio-device/src/device.rs)
only after 30 s of continuous replies without a successful `91:1` probe.
Once the controller includes the extension version in a [GET reply](../../../mcu/crates/miio-device/src/device/downlink.rs),
it disables this network reset until the controller restarts. A lost session
requires a fresh probe to enable commissioning again.

After replacing the companion firmware with the original one, unplug the unit
once. The same applies after a LAN client has read `91:1` through an original
host. The original controllers of 4 and 4 Pro send `restore` after about nine seconds.

### Two keys

Power and Mode on 4 and 4 Pro, Mode and Plasma on Elite and both keys on Smartmi
have a hold of their own. The action depends on the host.

| Host | Held for the short time | Held for 15 s |
|---|---|---|
| Companion, service 91 currently armed | Asks for commissioning, on release | Factory reset |
| Original | Factory reset, without waiting for release | — |
| Not known yet | Nothing | Factory reset |

The short hold follows the original timing of 6.6 s on 4 and 4 Pro, 9.9 s
on Elite and 6.1 s on Smartmi. A factory reset restores the default settings and
sends `restore`. The unit switches off on every panel. Counters,
filter, country and display unit stay. The ring shows what comes, for a factory
reset with the seconds left. The child lock blocks the two keys on Elite. On the
others it does not, and it comes off.

## Smartmi

The front key starts the unit when off or advances the mode when on. A tap
lasts 50–1999 ms. Holding for at least 2000 ms switches power off. The rear
key cycles brightness on release after 50–4999 ms.

The [pairing screen](../../gallery/walkthrough/controls.md#pairing-and-identify) shows the
QR and 11-digit code together. Neither key selects a separate 21-digit page.

The serial sensor supplies [validated IDs](../../drivers/inputs/buttons.md) independently
of the keys. The application enables this path when gestures are enabled and
the link is outside update hold. The control handler also requires power on.

| ID | Effect |
|---|---|
| 1 | Clear feedback and return to the main reading |
| 2 | Show filter life, or a notice without a readable tag |
| 3 | Advance the mode |
| 4 | Reverse the mode cycle |
| 5 | Switch off after eight consecutive validated ID 5 observations |

IDs 1–4 clear the repeat count. Disabling gestures clears it too. Incomplete
frames do not generate observations.

## Shared rules for Elite, 4, 4 Pro and Smartmi

On the motor fault screen, hold Mode (the front key on Smartmi) for 3 s,
release it and tap the same key within 5 s to request a fan restart.
The countdown expires even when the display is offline. A different key
cancels the prompt. Turning the unit off and on with the local power key
can also clear the latch. A host power command leaves it set.

Child lock blocks all local actions except the restart confirmation, the mode-key lock toggle where
available and the [two keys](#two-keys). A blocked action requests the profile's lock event and shows a
notice with a padlock. On Elite, 4 and 4 Pro hold Mode as specified above to
unlock. On Smartmi clear `7:1` from the host.

With power off, power, lock and pairing actions remain available where mapped.
An update hold cancels a pending gesture. The
[panel](../../../mcu/crates/ui/src/panel/product.rs) shows feedback for accepted
actions.

See the [3H gesture tests](../../../mcu/crates/ui/tests/gestures.rs), [3H input
simulation](../../../sim/cortexsim/tests/gestures.rs) and [product panel tests](../../../mcu/crates/ui/tests/product_keys.rs).
