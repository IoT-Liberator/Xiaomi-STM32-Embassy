# Controls and status icons

[Display walkthrough](README.md) · [Readings](sensors.md) · [Controls](controls.md) · [Sources](external-sources.md) · [Warnings](alerts.md)

[Modes](#operating-modes) · [Display and sound](#display-and-sound) · [3H holds](#3h-button-holds) · [Pairing](#pairing-and-identify)

## Operating modes

Look for the same symbol in the lower right after the two-second preview.
Smartmi has Auto, Sleep and Favorite. The other four OLED models also have
three manual levels. One heart represents every Favorite setting.

| Selection | While running |
| :---: | :---: |
| ![Auto selection](../../../sim/golden/ui/mode_auto.png) | ![Auto symbol in the footer](../../../sim/golden/ui/main_pm12.png) |
| ![Sleep selection](../../../sim/golden/ui/mode_sleep.png) | ![Sleep symbol in the footer](../../../sim/golden/ui/main_sleep.png) |
| ![Favorite selection](../../../sim/golden/ui/mode_favorite.png) | ![Favorite symbol in the footer](../../../sim/golden/ui/main_favorite.png) |
| ![Level 1 selection](../../../sim/golden/ui/mode_level1.png) | ![Level 1 symbol in the footer](../../../sim/golden/ui/main_level1.png) |
| ![Level 2 selection](../../../sim/golden/ui/mode_level2.png) | ![Level 2 symbol in the footer](../../../sim/golden/ui/main_level2.png) |
| ![Level 3 selection](../../../sim/golden/ui/mode_level3.png) | ![Level 3 symbol in the footer](../../../sim/golden/ui/main_level3.png) |

## Display and sound

A short rear-button press changes brightness on 3H. The preview lasts
two seconds. Selecting Off then lets the screen go dark.

| Bright | Dim | Off |
| :---: | :---: | :---: |
| ![Bright](../../../sim/golden/ui/brightness_bright.png) | ![Dim](../../../sim/golden/ui/brightness_dim.png) | ![Off](../../../sim/golden/ui/brightness_off.png) |

| Wi-Fi unconfigured | Connecting |
| :---: | :---: |
| ![Gray Wi-Fi with an exclamation mark](../../../sim/golden/ui/net_unprovisioned.png) | ![One frame of the connecting animation](../../../sim/golden/ui/net_connecting.png) |

| Local network | Cloud connected |
| :---: | :---: |
| ![Gray Wi-Fi arcs](../../../sim/golden/ui/net_local.png) | ![White Wi-Fi arcs](../../../sim/golden/ui/main_pm12.png) |

| Lock indicator | Key press refused |
| :---: | :---: |
| ![Lock beside PM2.5](../../../sim/golden/ui/main_lock.png) | ![Closed lock fills the screen](../../../sim/golden/ui/note_child_lock.png) |

| Child lock hold | Unlock hold |
| :---: | :---: |
| ![Child lock hold](../../../sim/golden/ui/hold_lock.png) | ![Unlock hold](../../../sim/golden/ui/hold_unlock.png) |

| Unlocked | Cancelled |
| :---: | :---: |
| ![Unlocked](../../../sim/golden/ui/note_unlocked.png) | ![Cancelled](../../../sim/golden/ui/note_cancelled.png) |

| Sound on | Sound off |
| :---: | :---: |
| ![Sound on](../../../sim/golden/ui/note_sound_on.png) | ![Sound off](../../../sim/golden/ui/note_sound_off.png) |

[Network animation timing](../../apps/purifier/oled.md#main-screen) · [Panel keys by model](../../apps/purifier/controls.md)

## 3H button holds

The loops replay the pressed keys every 100 ms. The times below start
when you press the key. Single-key animations begin one second later,
when the ring appears. Releasing the key chooses the action in the ring.

| Ring begins | Ready to release |
| :---: | :---: |
| ![Empty ring for Power off](../../../sim/golden/ui/hold_empty.png) | ![Complete ring for Power off](../../../sim/golden/ui/hold_full.png) |

| Power on | Power off |
| :---: | :---: |
| ![Power on](../../../sim/golden/ui/hold_power_on.png) | ![Power off](../../../sim/golden/ui/hold_power_off.png) |

[Front-key animation](README.md#animated-gestures) · Hold for at least 3 s, then release.

| Enable sounds | Mute sounds |
| :---: | :---: |
| ![Enable sounds](../../../sim/golden/ui/hold_sound_on.png) | ![Mute sounds](../../../sim/golden/ui/hold_sound_off.png) |

[Rear-button animation](README.md#animated-gestures) · Release at 3 s to under 6 s for sound.

### Ask the host for a code

| Continue holding the rear button | Code request |
| :---: | :---: |
| ![Rear button held through the sound and code thresholds](../../images/3h/matter-code.gif) | ![Code request](../../../sim/golden/ui/hold_matter_code.png) |

With a compatible host, release from 6 s to under 10 s. At 10 s the
request is cancelled. [3H key rules](../../apps/purifier/controls.md#3h)

### Use both keys

| Pairing and reset countdown | Network reset hold |
| :---: | :---: |
| ![Two-key hold through the factory reset threshold](../../images/3h/factory-reset.gif) | ![Two-key hold on an original host approaching five seconds](../../images/3h/network-reset.gif) |

If a pairing or network symbol appears, the reset countdown replaces it
at 5 s. With an unknown host and the keys unlocked, the countdown starts
immediately. Release from 5 s to just before 15 s to request pairing with a
compatible Matter host or network reset with a recognized original host.
An unknown host receives neither request.

| Pairing | Network reset |
| :---: | :---: |
| ![Pairing](../../../sim/golden/ui/hold_pairing.png) | ![Network reset](../../../sim/golden/ui/hold_network_reset.png) |

| Unlock and pair | Unlock and reset |
| :---: | :---: |
| ![Unlock and pair](../../../sim/golden/ui/hold_unlock_pairing.png) | ![Unlock and reset](../../../sim/golden/ui/hold_unlock_reset.png) |

| Factory reset countdown | Reset in progress |
| :---: | :---: |
| ![Seven seconds left on the countdown](../../../sim/golden/ui/hold_factory_reset.png) | ![Reset in progress](../../../sim/golden/ui/note_resetting.png) |

**A full 15-second hold requests a factory reset automatically.** The
animation discards the action.

### Confirm filter reset or fan restart

| Filter reset hold | Fan restart hold |
| :---: | :---: |
| ![Rear button held with the filter door open](../../images/3h/filter-reset.gif) | ![Front touch key held during a motor fault](../../images/3h/fan-restart.gif) |

For filter reset, turn off child lock, open the filter door and hold the
rear button for at least 5 s. For a latched motor fault, close the door
and hold the front key for at least 3 s. Fan restart remains available
with child lock enabled. Release to open the corresponding prompt.

| Filter reset prompt | Fan restart prompt |
| :---: | :---: |
| ![Filter reset prompt](../../../sim/golden/ui/confirm_filter.png) | ![Fan restart prompt](../../../sim/golden/ui/3h_confirm_restart.png) |

Press the front key before 5 s elapse to confirm. The rear button or
timeout cancels. See [warnings on the other panels](alerts.md).

## Pairing and Identify

| Pairing QR | Large manual code |
| :---: | :---: |
| ![Synthetic QR and a four-three-four digit example](../../../sim/golden/ui/qr_pairing.png) | ![Eleven zeros in three groups](../../../sim/golden/ui/qr_code.png) |

| Wider QR example | Long manual code |
| :---: | :---: |
| ![Longer synthetic QR payload](../../../sim/golden/ui/qr_v2.png) | ![Twenty-one zeros in groups of seven](../../../sim/golden/ui/qr_code21.png) |

The examples use zero digits and cannot commission a device. A short
touch switches pages on 3H. On Elite, 4 and 4 Pro use the rear-key hold.
Smartmi shows the QR and 11-digit code together. Its buttons cannot
switch to the separate 21-digit page.

| Five minutes left | Lock on and climate unavailable |
| :---: | :---: |
| ![Five minutes left](../../../sim/golden/ui/main_window_300.png) | ![A timer and PM2.5 remain visible without climate measurements](../../../sim/golden/ui/main_window_lock_bare.png) |

| No free controller slot | Identify |
| :---: | :---: |
| ![Matter mark with warning triangle](../../../sim/golden/ui/note_no_slot.png) | ![Matter mark in a ring during the bright half of the blink](../../../sim/golden/ui/identify.png) |

Identify alternates bright and dark every half second.
[Pairing and Identify behavior](../../apps/purifier/oled.md#pairing-and-identify)

[Back to the walkthrough](README.md) · [How the frames were produced](rendering.md)
