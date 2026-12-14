#!/usr/bin/env python3
"""Generate crates/ui/src/assets.rs: glyphs, icons and ring tables for the OLED UI.

Usage: gen.py <dir with Inter-{ExtraLight,Light,Regular,Medium}.otf> [out.rs]

Glyphs are rendered with the FreeType autohinter in light mode (vertical snapping only, glyph
widths kept), at whole-pixel pen positions, and stored as 4-bit coverage (left pixel in the
high nibble). Shapes with curves are drawn at 8x and box-averaged down, then quantized to 4
bits, so the firmware never antialiases at run time.

The output is committed; the firmware build does not run this script. Re-run it after changing
a font, a size, a character set or a shape, and commit the result.
"""
import math
import os
import sys

import freetype
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
SS = 8  # supersampling factor for shapes

# Font table: (Rust name, weight, pixel size, strings drawn with it). Only the characters of
# these strings are generated; the screens draw the same strings, and a test (tests/ui.rs) checks
# that every character they draw exists.
DIGITS = "0123456789"
MODES = ["Sleep", "Level 1", "Level 2", "Level 3", "Favorite", "Auto"]
HOLD_TITLES = ["Power on", "Power off", "Sound on", "Sound off", "Matter code", "Pairing",
               "Unlock + pairing", "Network reset", "Unlock + net reset", "Factory reset",
               "Reset filter", "Restart fan"]
FONTS = [
    ("EXTRALIGHT_42", "ExtraLight", 42, [DIGITS, "-"]),
    ("EXTRALIGHT_34", "ExtraLight", 34, [DIGITS, "-"]),
    ("EXTRALIGHT_40", "ExtraLight", 40, [DIGITS, "%"]),
    ("LIGHT_22", "Light", 22, [DIGITS]),
    ("LIGHT_16", "Light", 16, [DIGITS, "Filter remaining"]),
    ("LIGHT_12", "Light", 12, MODES),
    ("LIGHT_10", "Light", 10, [DIGITS, "Close it to resume", "Fault", "Hold both 5 s to unlock",
                               "Life counted by hours", "Keep it plugged in", "Not saved"]),
    ("LIGHT_9", "Light", 9, [DIGITS, "cancels in s"]),
    ("REGULAR_16", "Regular", 16, MODES + ["Off", "Dim", "Bright"]),
    ("REGULAR_14", "Regular", 14, ["Updating"]),
    ("REGULAR_12", "Regular", 12, ["Filter door open", "Fan stopped", "Child lock on", "Cancelled",
                                   "Resetting\u2026", "Filter tag not read", "Sound on", "Sound off",
                                   "Air Purifier", "No free controller slot", "Filter reset",
                                   "Fan restarted"]),
    ("REGULAR_11", "Regular", 11, ["Tap to confirm"]),
    ("REGULAR_10", "Regular", 10, [DIGITS, "%"] + MODES + ["Mode", "Brightness", "Pairing code"]),
    ("REGULAR_9", "Regular", 9, [DIGITS, "\u00b0CF%-:"]),
    ("REGULAR_8", "Regular", 8, [DIGITS, "PM2.5 \u00b5g/m\u00b3", "release to apply",
                                 "hold to 15 s: factory reset", "release: pairing only", "release: network reset",
                                 "hold on: Matter code", "release to show", "release to confirm",
                                 "Hold rear button 5 s", "to reset filter life",
                                 "Close door, hold touch 3 s", "to restart the fan", "Do not unplug",
                                 "Reinsert filter to retry"]),
    ("MEDIUM_13", "Medium", 13, [DIGITS, "Reset filter?", "Restart fan?"]),
    ("MEDIUM_12", "Medium", 12, HOLD_TITLES),
]

# Progress ring: centre (64, 36) on a pixel corner, outer radius 28, width 4.
RING_CX, RING_CY, RING_R, RING_W = 64, 36, 28, 4
RING_STEPS = 512  # angular resolution of the fill
RING_BG = 50  # gray of the unfilled track, 0-255


def q4(v):
    return (v * 15 + 127) // 255


def pack(rows):
    """rows: list of lists of 4-bit values -> bytes, rows padded to whole bytes."""
    out = []
    for row in rows:
        r = list(row) + ([0] if len(row) % 2 else [])
        for i in range(0, len(r), 2):
            out.append((r[i] << 4) | r[i + 1])
    return out


def rust_char(ch):
    if ch in "\\'":
        return "'\\" + ch + "'"
    if ord(ch) > 0x7E:
        return "'\\u{%x}'" % ord(ch)
    return "'" + ch + "'"


def hexbytes(data):
    return ", ".join(f"0x{b:02X}" for b in data)


def render_font(path, px, chars):
    face = freetype.Face(path)
    face.set_pixel_sizes(0, px)
    flags = freetype.FT_LOAD_RENDER | freetype.FT_LOAD_FORCE_AUTOHINT | freetype.FT_LOAD_TARGET_LIGHT
    ascent = (face.size.ascender + 32) >> 6
    glyphs = []
    for ch in sorted(set(chars)):
        face.load_char(ch, flags)
        g = face.glyph
        bm = g.bitmap
        rows = []
        for r in range(bm.rows):
            row = bm.buffer[r * bm.pitch: r * bm.pitch + bm.width]
            rows.append([q4(a) for a in row])
        # Trim empty rows and columns so that blank space costs nothing.
        left, top = g.bitmap_left, g.bitmap_top
        while rows and not any(rows[0]):
            rows.pop(0)
            top -= 1
        while rows and not any(rows[-1]):
            rows.pop()
        if rows:
            while not any(r[0] for r in rows):
                rows = [r[1:] for r in rows]
                left += 1
            while not any(r[-1] for r in rows):
                rows = [r[:-1] for r in rows]
        w = len(rows[0]) if rows else 0
        h = len(rows)
        adv = (g.advance.x + 32) >> 6
        glyphs.append((ch, left, top, w, h, adv, pack(rows)))
    return ascent, glyphs


def supersample(size, draw_fn):
    """Draw at SS x with draw_fn(draw, k) and box-average to size; returns 'L' image."""
    big = Image.new("L", (size[0] * SS, size[1] * SS), 0)
    draw_fn(ImageDraw.Draw(big), SS)
    return big.resize(size, Image.BOX)


def K(box, k):
    return tuple(v * k for v in box)


def crop_bitmap(img):
    """'L' image -> (x, y, w, h, packed 4-bit rows) of its non-zero area."""
    bbox = img.getbbox()
    if bbox is None:
        return 0, 0, 0, 0, []
    x0, y0, x1, y1 = bbox
    rows = [[q4(img.getpixel((x, y))) for x in range(x0, x1)] for y in range(y0, y1)]
    return x0, y0, x1 - x0, y1 - y0, pack(rows)


def shapes():
    W, H = 128, 96
    out = {}

    def aa(name, fn):
        out[name] = crop_bitmap(supersample((W, H), fn))

    def plain(name, fn):
        im = Image.new("L", (W, H), 0)
        fn(ImageDraw.Draw(im))
        out[name] = crop_bitmap(im)

    # Mode list: frame around the selected row (row top at y = 22).
    aa("SELECT_FRAME", lambda g, k: g.rounded_rectangle(K((14, 21, 114, 44), k), 5 * k, outline=255, width=k))
    # Confirmation button.
    aa("CONFIRM_FRAME", lambda g, k: g.rounded_rectangle(K((20, 34, 108, 61), k), 6 * k, outline=255, width=2 * k))
    # Update bar frame and the two ends of its fill (5 px high, radius 2).
    aa("UPDATE_FRAME", lambda g, k: g.rounded_rectangle(K((16, 46, 112, 54), k), 4 * k, outline=255, width=k))
    aa("BAR_END_LEFT", lambda g, k: g.rounded_rectangle(K((18, 48, 30, 52), k), 2 * k, fill=255))
    # Pairing page: frame of the code column, for QR version 1 (3 px) and version 2 (2 px).
    for name, x0 in (("CODE_FRAME_V1", 87), ("CODE_FRAME_V2", 74)):
        aa(name, lambda g, k, x0=x0: g.rounded_rectangle(K((x0, 4, 128, 92), k), 5 * k, outline=255, width=k))

    def lock_small(g, k, x=116, y=1):
        g.rounded_rectangle(K((x, y + 4.5, x + 8, y + 11), k), k * 1.2, fill=255)
        g.arc(K((x + 1.5, y, x + 6.5, y + 9), k), 180, 360, fill=255, width=int(k * 1.3))

    aa("LOCK_SMALL", lock_small)

    def lock_big(g, k):
        g.rounded_rectangle(K((55.5, 16, 72.5, 31), k), 2 * k, fill=255)
        g.arc(K((58, 5, 70, 25), k), 180, 360, fill=255, width=int(2.2 * k))
        g.ellipse(K((62.5, 21, 65.5, 24), k), fill=0)
        g.rectangle(K((63.3, 23, 64.7, 27), k), fill=0)

    aa("LOCK_BIG", lock_big)

    def door(d):
        d.rectangle((50, 8, 77, 34), outline=255, width=2)
        d.line((77, 8, 86, 14), fill=255, width=2)
        d.line((86, 14, 86, 40), fill=255, width=2)
        d.line((77, 34, 86, 40), fill=255, width=2)

    plain("DOOR", door)

    def warn(d):
        d.polygon([(64, 6), (80, 34), (48, 34)], outline=255)
        d.line((64, 15, 64, 26), fill=255, width=2)
        d.point((64, 30), fill=255)

    plain("WARNING", warn)

    def wifi(d, x=3, y=2):
        for r in (9, 6, 3):
            d.arc((x + 5 - r, y + 9 - r, x + 5 + r, y + 9 + r), 225, 315, fill=255, width=1)
        d.point((x + 5, y + 8), fill=255)

    plain("WIFI", wifi)

    def boot(g, k):
        g.ellipse(K((44, 14, 84, 54), k), outline=255, width=2 * k)
        for j, yy in enumerate((26, 34, 42)):
            pts = [(x * k, (yy + 2.5 * math.sin((x - 50) / 28 * 2 * math.pi + j)) * k) for x in range(52, 77)]
            g.line(pts, fill=230, width=2 * k)

    aa("BOOT_LOGO", boot)

    # Matter logo: dark on light in the source; stored as ink (light on black).
    logo = Image.open(os.path.join(HERE, "matter-logo-16.png")).convert("L").point(lambda v: 255 - v)
    rows = [[q4(logo.getpixel((x, y))) for x in range(16)] for y in range(16)]
    out["MATTER_LOGO"] = (0, 0, 16, 16, pack(rows))
    return out


def ring_tables():
    """Per-pixel coverage of the ring track and the angular span of each pixel, plus the end
    cap positions and cap discs at quarter-pixel offsets."""
    r_out, r_in = RING_R, RING_R - RING_W
    pixels = []
    n = SS * SS
    for py in range(RING_CY - r_out - 1, RING_CY + r_out + 1):
        for px in range(RING_CX - r_out - 1, RING_CX + r_out + 1):
            angles = []
            for sy in range(SS):
                for sx in range(SS):
                    x = px + (sx + 0.5) / SS - RING_CX
                    y = py + (sy + 0.5) / SS - RING_CY
                    d = math.hypot(x, y)
                    if r_in <= d <= r_out:
                        # Clockwise from 12 o'clock, 0..1.
                        a = (math.atan2(x, -y) / (2 * math.pi)) % 1.0
                        angles.append(a)
            if not angles:
                continue
            cov = len(angles)
            lo = int(min(angles) * RING_STEPS * 64)
            hi = int(math.ceil(max(angles) * RING_STEPS * 64))
            pixels.append((px, py, cov * 255 // n if cov < n else 255, lo, hi))
    # End cap centres in quarter pixels, on the middle of the track.
    rc = r_out - RING_W / 2
    caps = []
    for i in range(RING_STEPS + 1):
        t = 2 * math.pi * i / RING_STEPS
        cx = RING_CX + rc * math.sin(t)
        cy = RING_CY - rc * math.cos(t)
        caps.append((int(round(cx * 4)), int(round(cy * 4))))
    # Discs of diameter RING_W at quarter-pixel offsets; 6x6 cells from floor(centre) - 3.
    discs = []
    for fy in range(4):
        for fx in range(4):
            cx = 3 + fx / 4
            cy = 3 + fy / 4
            img = supersample((6, 6), lambda g, k, cx=cx, cy=cy: g.ellipse(
                K((cx - RING_W / 2, cy - RING_W / 2, cx + RING_W / 2, cy + RING_W / 2), k), fill=255))
            rows = [[q4(img.getpixel((x, y))) for x in range(6)] for y in range(6)]
            discs.append(pack(rows))
    return pixels, caps, discs


def main():
    font_dir = sys.argv[1]
    out_path = sys.argv[2] if len(sys.argv) > 2 else os.path.join(HERE, "..", "..", "ui", "src", "assets.rs")
    lines = [
        "// @generated by crates/ui-3h/assets/gen.py from Inter 4.0 (SIL OFL 1.1). Do not edit.",
        f"// FreeType {'.'.join(map(str, freetype.version()))}, autohinter light, 4-bit coverage.",
        "#![allow(clippy::unreadable_literal, missing_docs)]",
        "use crate::gfx::{Bitmap, Font, Glyph};",
        "",
    ]
    total = 0
    for name, weight, px, strings in FONTS:
        chars = "".join(strings)
        ascent, glyphs = render_font(os.path.join(font_dir, f"Inter-{weight}.otf"), px, chars)
        lines.append(f"/// Inter {weight} {px} px.")
        lines.append(f"pub static {name}: Font = Font {{ ascent: {ascent}, glyphs: &[")
        for ch, left, top, w, h, adv, data in glyphs:
            total += len(data) + 8
            lines.append(
                f"    Glyph {{ ch: {rust_char(ch)}, left: {left}, top: {top}, w: {w}, h: {h}, adv: {adv}, data: &[{hexbytes(data)}] }},"
            )
        lines.append("] };")
        lines.append("")
    for name, (x, y, w, h, data) in shapes().items():
        total += len(data)
        lines.append(f"pub static {name}: Bitmap = Bitmap {{ x: {x}, y: {y}, w: {w}, h: {h}, data: &[{hexbytes(data)}] }};")
    lines.append("")
    pixels, caps, discs = ring_tables()
    lines.append(f"pub const RING_STEPS: u16 = {RING_STEPS};")
    lines.append(f"pub const RING_BG: u8 = {RING_BG};")
    lines.append("/// Ring pixels: x, y, coverage 0-255, first and last angle in 1/64 steps.")
    lines.append("pub static RING_PIXELS: [(u8, u8, u8, u16, u16); %d] = [" % len(pixels))
    for p in pixels:
        lines.append("    (%d, %d, %d, %d, %d)," % p)
    lines.append("];")
    lines.append("/// End cap centre per step, in quarter pixels.")
    lines.append("pub static RING_CAPS: [(u16, u16); %d] = [" % len(caps))
    for i in range(0, len(caps), 8):
        lines.append("    " + " ".join("(%d, %d)," % c for c in caps[i:i + 8]))
    lines.append("];")
    lines.append("/// Cap discs, 6x6, by quarter-pixel offset (y * 4 + x); origin floor(centre) - 3.")
    lines.append("pub static RING_DISCS: [[u8; 18]; 16] = [")
    for d in discs:
        lines.append(f"    [{hexbytes(d)}],")
    lines.append("];")
    total += len(pixels) * 8 + len(caps) * 4 + 16 * 18
    with open(out_path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(f"wrote {out_path}: about {total} bytes of tables")


if __name__ == "__main__":
    main()
