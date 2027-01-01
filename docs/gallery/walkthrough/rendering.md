# How the gallery is made

[Display walkthrough](README.md) · [Screen logic](../../apps/purifier/oled.md) · [Display drivers](../../drivers/displays/oled.md)

## What the pictures show

The firmware draws **128 × 96 pixels** with **16 gray levels**. The 11 px
Inter Regular labels use Normal autohinting. Other sizes use Light hinting.
Open the PNG at its native resolution to inspect the strokes.

The [reference scenes](../../../mcu/crates/ui/tests/golden.rs) feed synthetic
inputs to the renderer. They include individual states such as a four-digit
reading or a treatment icon. A scene alone cannot establish that a specific
sensor, radio or button produces that state on a physical unit.

The [CortexSim display tests](../../../sim/cortexsim/tests/display.rs) check
the pixels sent by compiled firmware. The [source page tests](../../../sim/cortexsim/tests/particles/source_display.rs)
exercise a simulated host. [Physical observations](../../validation/units.md) list actual
devices and builds. Original firmware captures belong to the separate
[comparison study](../comparison/README.md).

## Single frames

The [startup loop](README.md#startup) passes through these two states.

| Logo | Ring turning |
| :---: | :---: |
| ![Logo at one second](../../../sim/golden/ui/boot.png) | ![Turning ring at 1.6 seconds](../../../sim/golden/ui/boot_turning.png) |

These pairs exercise the treatment symbols in isolation. The Elite Plasma
key triggers its corresponding feedback. The full-screen UV and ionizer
pictures are rendering examples. Look for their small indicators on the
[home screen](sensors.md#indicators-on-each-panel) during normal use.

| Function on | Function off |
| :---: | :---: |
| ![4 Pro ionizer on](../../../sim/golden/ui/4pro_ionizer_on.png) | ![4 Pro ionizer off](../../../sim/golden/ui/4pro_ionizer_off.png) |
| ![Elite plasma on](../../../sim/golden/ui/elite_plasma_on.png) | ![Elite plasma off](../../../sim/golden/ui/elite_plasma_off.png) |
| ![Elite UV on](../../../sim/golden/ui/elite_uv_on.png) | ![Elite UV off](../../../sim/golden/ui/elite_uv_off.png) |

## Sensor examples

The [renderer tests](../../../mcu/crates/ui/tests/golden.rs) supply indices
39 and 8 directly. The [firmware test](../../../sim/cortexsim/tests/display.rs)
injects the corresponding UART frames. With PM2.5 at 20, the words at
offsets 8 and 10 are 80 and 8.
[H44 selector 1](../../drivers/sensors/particles.md#h44-secondary-channel) yields
`(80 − 20) × 13 / 20 = 39`. Selector 0 takes the direct index 8.
The companion sees 80 on `91:11` and the separate unitless index on
`91:15`. The mass interpretation of the H44 field remains provisional.

On Smartmi the gas index moves from 60 to 350 after one second. Gas
requests 1,728 RPM. At index 39, COARSE already requests 1,728 RPM and
keeps the tie. At index 8 it requests 420 RPM and PM2.5 requests 1,025 RPM,
so gas wins. Its request exceeds three quarters of the 2,150 RPM ceiling.
These numbers precede the motor ramp. The [bar examples](sensors.md)
also include particle-only control with `91:57` body `02 00`.

The [binding examples](../../../mcu/crates/ui/tests/binding/gallery.rs) use
3H snapshots and variants with the 4 Pro and Elite icons. The
[renderer tests](../../../mcu/crates/ui/tests/sources.rs) use a logical clock.
The three-second name interval includes a 160 ms fade at each end.
Long names get an ellipsis. Unsupported glyphs use a question mark.
An unnamed source is shown as `Sensor`. Identical names still identify
distinct sources internally. Physical timing depends on panel refresh.

[Page selection](../../../mcu/crates/ui/src/panel/sources.rs) · [Drawing](../../../mcu/crates/ui/src/screens/sources.rs) · [Host protocol](../../protocols/service-91/external-air.md)

## Check the pictures

Run from the repository root to compare every reference PNG with the renderer.

```sh
cd mcu
cargo test --locked -p purifier-ui --test golden
```

To regenerate the reference PNGs and the [3H animations](../../../mcu/crates/ui/examples/gallery.rs),
run these commands from `mcu/` with ImageMagick 7 installed.

```sh
UI_GOLDEN_UPDATE=1 cargo test --locked -p purifier-ui --test golden
cargo run --locked -p purifier-ui --example gallery -- ../docs/images/3h
```

The animation generator replays 3H gestures through the
[common OLED key state machine](../../../mcu/crates/ui/src/keys/panel.rs)
in 100 ms steps. It records held keys and discards all actions.

[Back to the walkthrough](README.md)
