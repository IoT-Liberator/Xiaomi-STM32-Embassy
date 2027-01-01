# Purifier OLED artwork

[The host generator](src/main.rs) renders a 128 × 96 panel with 16 gray levels.
It writes [glyphs and icons](../src/assets.rs) and [pictures by model](../src/art.rs).
The firmware consumes those two checked-in files. The [UI build script](../build.rs)
reads the selected product's artwork declaration and includes that enclosure and
its treatment graphics in the ARM build. Host rendering and tests include every
enclosure. This directory has its own Cargo workspace, so the font renderer and
image decoder stay on the host.

## Reproduce the tables

Use the [MCU Rust toolchain](../../../rust-toolchain.toml), a C compiler and
zlib development files. The lockfile selects the FreeType bindings and
their bundled renderer. Supply a directory containing these Inter 4.0
OpenType files from the same font release. Their [license](LICENSE-OFL-copyright.txt)
covers the typeface.

| File | SHA-256 |
| --- | --- |
| Inter-ExtraLight.otf | `b146e6b5c6f991616fc37b227c0195d708034693b4fc8d7cbd92bc47de2b3424` |
| Inter-Light.otf | `dce4a03976780ed6ddf6e3f7652f27df14f5dbee9238053d54dfb672dd6e67c0` |
| Inter-Medium.otf | `1e65171fccd6f445b7742728454620ec2867356c849af78e71bf2c4f0e3d97ba` |
| Inter-Regular.otf | `be6d709dcb730ddaf050cbdae6fe89bd56d5d14dc66885639bbf6f06bd03521b` |

From this directory, set `FONT_DIR` to that directory. A second argument
directs both files to a separate directory for comparison.

```sh
cargo run --release --locked -- "$FONT_DIR" target/render
cmp target/render/assets.rs ../src/assets.rs
cmp target/render/art.rs ../src/art.rs
```

Omit `target/render` to update the checked-in tables. Run the encoder tests
and the firmware renderer tests after an edit.

```sh
cargo test --locked
cargo test --locked --manifest-path ../../../Cargo.toml -p purifier-ui
```

## Edit the design

- [Fonts](src/fonts.rs) defines the weight, size and displayed strings for
  each character set. Each glyph keeps its advance after blank borders are
  cropped. FreeType autohinting uses the Normal target at 11 px for the
  shared label face and Light at every other size. Both retain grayscale
  antialiasing. Each font stores one byte-aligned stream of glyphs. The
  generator checks that each Unicode scalar and byte offset fits in 16 bits.
  Each glyph has an eight-byte descriptor. Two signed four-bit offsets give
  its left edge relative to the pen and its lower edge relative to the
  baseline. The font declaration rejects offsets outside −8 through +7.
  Subtracting the ink height restores the top edge with no rounding.
  Drawing stops at the glyph's width and height. The [text tests](../tests/text.rs)
  exercise character coverage, including unsupported non-BMP characters.
- [Icons](src/icons.rs) composes [source layers](icons/) with text,
  coverage masks, alert badges and diagonal strokes. Some layers supply
  just part of an icon. For example, the speaker drawings contain the
  sound waves, and the renderer supplies the cone and mute bar.
- [Device drawings](devices/) are the projected views of each enclosure
  before downsampling. Edit a view directly. Each folder uses the enclosure identifier from the
  [product artwork declarations](../../../products/purifier/).
  [The catalogue](src/devices.rs) pairs the available views and treatment
  icons with their public names. Both fan sizes come from one drawing.
- [The filter renderer](src/filter.rs) computes both filter sizes from a
  hollow cylinder and two rims. Its pleat pitch accounts for the viewing scale.
- [The Matter mark](matter-logo.png) is dark on a light background.
  The renderer inverts and resizes it for each use. On [the boot screen](boot-logo.png)
  it clears the circle reserved for the animated ring.

Use 8-bit grayscale PNG without alpha for artwork. A layer in `icons/` or
`devices/` spans 1024 × 768 pixels. Each 8 × 8 square contributes one pixel
on the display. Its position on the canvas is the position on the panel.
[Sampling](src/image.rs) averages each axis independently and uses Lanczos
for fractional scale changes. [Encoding](src/encode.rs) rounds to four bits,
removes black borders and stores runs of black and solid pixels alongside
individual gray samples. The [decoder](../src/gfx.rs) reads the same
four-bit coverage across row boundaries without a scratch buffer.
The [golden tests](../tests/golden.rs) check rendered frames independently.
