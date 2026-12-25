#!/usr/bin/env python3
"""Generate the tables of crates/ui: glyphs and icons (assets.rs) and the pictures of each
purifier (art.rs).

Usage: gen.py <dir with Inter-{Light,ExtraLight,Regular,Medium}.otf> [output dir]

Needs freetype-py, Pillow and NumPy. Glyphs come from the FreeType autohinter in light mode, at
whole-pixel pen positions. Shapes are drawn at 8x or with exact coverage and averaged down to 4 bits,
so the firmware antialiases nothing but rings. The output is committed and the firmware build does
not run this script: run it after changing a font, a size, a character set or a shape.
"""
import re
import functools
import math
import os
import sys

import freetype
import numpy as np
from PIL import Image, ImageDraw, ImageOps

import devices
import filter as pleated

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "..", "ui", "src")
FONT_DIR = sys.argv[1] if len(sys.argv) > 1 else HERE
W, H = 128, 96
S = 8  # supersampling of curved shapes
OFF = 120  # gray of an icon whose function is off

DIGITS = "0123456789"
# Name, weight, pixel size, strings drawn with it. Only their characters are generated; a test
# (ui-3h/tests/ui.rs) checks that every string on screen is covered.
TITLES = ["Power on", "Power off", "Sound on", "Sound off", "Matter code", "Pairing", "Network reset",
          "Unlock + pairing", "Unlock + reset", "Factory reset", "Reset filter", "Restart fan",
          "Child lock", "Unlock", "Resetting"]
NAMES = ["Auto", "Sleep", "Level 1", "Level 2", "Level 3", "Favorite", "Child lock", "Unlocked"]
FONTS = [
    ("PM", "Light", 56, [DIGITS]),
    ("PM_SMALL", "Light", 47, [DIGITS]),
    ("LABEL", "Regular", 11, [DIGITS, "PM2.5", ":", "Do not unplug"]),
    ("SECOND", "Medium", 8, ["PM10", "TVOC"]),
    ("TIMER", "Medium", 10, [DIGITS, ":"]),
    ("CLIMATE", "Light", 20, [DIGITS, "\u2212"]),
    ("UNIT", "Regular", 10, [DIGITS, "\u00b0CF%", ":"]),
    ("NAME", "Regular", 15, NAMES),
    ("TITLE", "Regular", 14, TITLES),
    ("PERCENT", "Light", 32, [DIGITS]),
    ("PERCENT_100", "Light", 23, [DIGITS]),
    ("PERCENT_SIGN", "Regular", 13, ["%"]),
    ("CODE", "Medium", 14, [DIGITS]),
    ("CODE_TIME", "Regular", 9, [DIGITS, ":"]),
    ("CODE_BIG", "Light", 28, [DIGITS]),
    ("CODE_21", "Light", 22, [DIGITS]),
    ("UPDATE", "Light", 16, [DIGITS, "%"]),
]


# ---------------------------------------------------------------- glyphs

@functools.lru_cache(None)
def face(weight, px):
    f = freetype.Face(os.path.join(FONT_DIR, f"Inter-{weight}.otf"))
    f.set_pixel_sizes(0, px)
    return f


@functools.lru_cache(None)
def glyph(weight, px, ch):
    """(left, top, advance, coverage 0-255), without empty borders."""
    f = face(weight, px)
    if not f.get_char_index(ch):
        raise SystemExit(f"Inter {weight} has no {ch!r}")
    f.load_char(ch, freetype.FT_LOAD_RENDER | freetype.FT_LOAD_FORCE_AUTOHINT | freetype.FT_LOAD_TARGET_LIGHT)
    b = f.glyph.bitmap
    a = np.array(b.buffer, dtype=int).reshape(b.rows, b.pitch)[:, :b.width] if b.rows else np.zeros((0, 0), int)
    return f.glyph.bitmap_left, f.glyph.bitmap_top, f.glyph.advance.x >> 6, a


# ---------------------------------------------------------------- drawing

def coverage(inside):
    """Coverage of the area inside(x, y), from 16x16 samples a pixel."""
    k = 16
    yy, xx = np.mgrid[0:H * k, 0:W * k]
    return np.round(inside((xx + .5) / k, (yy + .5) / k).reshape(H, k, W, k).mean((1, 3)) * 255).astype(int)


def triangle(grow=0.):
    """The warning triangle. Its sides rise 2 px for each px across, so the edge repeats every two rows."""
    cx, top, n, o = 108.5, 59, 31, grow * 5 ** .5 / 2
    return coverage(lambda x, y: (y < top + n + grow) & (np.abs(x - cx) < (y - top) / 2 + o) & (y > top - grow))


def bar45(cx, cy, r, w, sign=1):
    """A 45 degree bar, w px across a row: every row has the same pixels."""
    return coverage(lambda x, y: (np.abs((x - cx) + sign * (y - cy)) < w / 2)
                    & (np.abs((x - cx) - sign * (y - cy)) < 2 * r))


class Canvas:
    def __init__(self):
        self.a = np.zeros((H, W), int)

    def put(self, x, y, b, g=255):
        for j in range(b.shape[0]):
            for i in range(b.shape[1]):
                if 0 <= x + i < W and 0 <= y + j < H:
                    self.a[y + j, x + i] = max(self.a[y + j, x + i], b[j, i] * g // 255)

    def lay(self, a):
        self.a = np.maximum(self.a, a)

    def text(self, x, base, s, px, weight, g):
        """Centred on x."""
        x = round(x - sum(glyph(weight, px, c)[2] for c in s) / 2)
        for c in s:
            left, top, adv, b = glyph(weight, px, c)
            self.put(x + left, base - top, b, g)
            x += adv

    def symbol(self, cx, cy, ch, px, weight, g=255):
        """A glyph with its ink centred on (cx, cy)."""
        b = glyph(weight, px, ch)[3]
        self.put(math.floor(cx - b.shape[1] / 2 + .5), math.floor(cy - b.shape[0] / 2 + .5), b, g)

    def aa(self, draw):
        big = Image.new("L", (W * S, H * S), 0)
        draw(ImageDraw.Draw(big))
        self.lay(np.asarray(big.resize((W, H), Image.BOX)).astype(int))

    def ring(self, x, y, d, w=1, g=255):
        self.aa(lambda D: (D.ellipse((x * S, y * S, (x + d) * S - 1, (y + d) * S - 1), fill=g),
                           D.ellipse(((x + w) * S, (y + w) * S, (x + d - w) * S - 1, (y + d - w) * S - 1), fill=0)))

    def rect(self, x, y, w, h, g=255):
        self.a[y:y + h, x:x + w] = np.maximum(self.a[y:y + h, x:x + w], g)

    def box(self, x, y, w, h, r, g=255, line=0):
        def draw(D):
            D.rounded_rectangle((x * S, y * S, (x + w) * S - 1, (y + h) * S - 1), r * S, fill=g)
            if line:
                D.rounded_rectangle(((x + line) * S, (y + line) * S, (x + w - line) * S - 1, (y + h - line) * S - 1),
                                    max(0, r - line) * S, fill=0)
        self.aa(draw)

    def slash(self, cx, cy, r):
        """The one cut for everything that is off or reset: a black gap, then the white bar."""
        self.a = self.a * (255 - bar45(cx, cy, r + 1.5, 10)) // 255
        self.lay(bar45(cx, cy, r, 4))


def drawn(fn, *args):
    c = Canvas()
    fn(c, *args)
    return c.a


# ---------------------------------------------------------------- icons

def moon(c, x, y, d, w, g=255):
    k = 16
    n = int(d * k)
    yy, xx = np.mgrid[0:n, 0:n] / k + .5 / k
    r = d / 2

    def shape(e):
        return (np.hypot(xx - r, yy - r) < r - e) & (np.hypot(xx - d * .86, yy - d * .22) > r * .88 + e)
    b = (shape(0) & ~shape(w)).reshape(int(d), k, int(d), k).mean((1, 3)) * 255
    c.put(x, y, b.astype(int), g)


def mode_symbol(c, m, x, y, d):
    big = d > 40
    cx, cy = x + d / 2, y + d / 2
    if m == "A":
        c.symbol(cx, cy, "A", 50 if big else 15, "Light" if big else "Regular")
    elif m == "F":
        c.symbol(cx, cy + (2 if big else 1), "\u2661", 57 if big else 15, "ExtraLight" if big else "Regular")
    elif m == "S":
        q = 42 if big else 12
        moon(c, int(cx - q / 2), int(cy - q / 2), q, 2.6 if big else 1.25)
    else:
        n, step, px = int(m), 14 if big else 4, 80 if big else 19
        for i in range(n):
            c.symbol(cx, cy + (i - (n - 1) / 2) * step, "~", px, "ExtraLight" if big else "Regular")


def small_mode(c, m):
    c.ring(106, 75, 20, 1, 200)
    mode_symbol(c, m, 106, 75, 20)


def big_mode(c, m):
    mode_symbol(c, m, 29, 2, 70)


def wifi_arc(c, r):
    cx, cy = 93.5, 91
    c.aa(lambda D: D.arc([(cx - r) * S, (cy - r) * S, (cx + r) * S, (cy + r) * S], 225, 315, fill=255, width=int(1.4 * S)))


def wifi_dot(c):
    cx, cy = 93.5, 91
    c.aa(lambda D: D.ellipse(((cx - 1.1) * S, (cy - 2) * S, (cx + 1.1) * S, (cy + .2) * S), fill=255))


def lock(c, x, y, big, open_=False):
    w, h, r, rise, dx = (36, 28, 22, 18, 14) if big else (9, 7, 5, 5, 3)
    lw = 2 if big else 1
    c.box(x, y, w, h, 3. if big else 1.5, 255, lw)
    ox, top = x + (w - r) // 2 + (dx if open_ else 0), y - rise
    c.aa(lambda D: D.arc((ox * S, top * S, (ox + r) * S - 1, (top + r) * S - 1), 180, 360, fill=255, width=lw * S))
    t = top + r // 2
    c.rect(ox, t, lw, y - t)
    c.rect(ox + r - lw, t, lw, max(2, (y - t) // 2) if open_ else y - t)


def bolt(c, cx, cy, k, g=255):
    pts = [(1.5, -6), (-3.6, 1), (-.4, 1), (-1.5, 6), (3.6, -1), (.4, -1)]
    c.aa(lambda D: D.polygon([((cx + x * k) * S, (cy + y * k) * S) for x, y in pts], fill=g))


def ion_small(c):
    c.ring(0, 6, 9, 1)
    c.rect(3, 10, 3, 1)
    c.ring(9, 3, 5, 1, 220)


def plasma_small(c):
    c.ring(0, 2, 14, 1)
    bolt(c, 7, 9, .82)


def uv_small(c):
    c.box(0, 3, 17, 12, 3, 220, 1)
    c.text(8.5, 12, "UV", 9, "Medium", 255)


def ion(c, on):
    g = 255 if on else OFF
    c.ring(38, 24, 44, 3, g)
    c.rect(51, 45, 18, 3, g)
    c.ring(80, 14, 18, 2.5, g)
    if not on:
        c.slash(60, 46, 19)


def plasma(c, on):
    g = 255 if on else OFF
    c.ring(34, 18, 60, 3, g)
    bolt(c, 64, 48, 3.5, g)
    if not on:
        c.slash(64, 48, 32)


def uv(c, on):
    g = 255 if on else OFF
    c.box(26, 22, 76, 52, 10, g, 3)
    c.text(64, 61, "UV", 36, "Medium", g)
    if not on:
        c.slash(64, 48, 34)


def sun(c, off):
    c.symbol(64, 34, "\u2600", 62, "Regular", 110 if off else 255)
    if off:
        c.slash(64, 34, 24)


def speaker(c, cx, cy, k, on):
    a, b, back = round(7 * k), round(4 * k), round(6 * k)
    c.lay(coverage(lambda x, y: ((x > cx - a - back) & (x < cx - a + .01) & (np.abs(y - cy) < b))
                   | ((x >= cx - a) & (x < cx) & (np.abs(y - cy) < b + (x - cx + a)))))
    if on:
        for r in (7, 12):
            box = [(cx + (1 - r) * k) * S, (cy - r * k) * S, (cx + (1 + r) * k) * S, (cy + r * k) * S]
            c.aa(lambda D: D.arc(box, -45, 45, fill=255, width=int(2.2 * S)))
    else:
        c.slash(cx, cy, round(13 * k))


def power(c):
    cx, cy, r, w = 64, 37, 12, 2.5
    c.aa(lambda D: (D.arc([(cx - r) * S, (cy - r) * S, (cx + r) * S, (cy + r) * S], -55, 235, fill=255, width=int(w * S)),
                    D.rounded_rectangle([(cx - w / 2) * S, (cy - r - 3) * S, (cx + w / 2) * S, (cy - 1) * S],
                                        w / 2 * S, fill=255)))


def pairing(c, reset):
    cx, cy, g = 64, 50, OFF if reset else 255
    for r in (11, 20, 29):
        c.aa(lambda D: D.arc([(cx - r) * S, (cy - r) * S, (cx + r) * S, (cy + r) * S], 228, 312, fill=g, width=4 * S))
    c.aa(lambda D: D.ellipse([(cx - 3) * S, (cy - 4) * S, (cx + 3) * S, (cy + 2) * S], fill=g))
    if reset:
        c.slash(60, 33, 17)


def cancelled(c):
    c.ring(29, 13, 70, 1.5)
    c.lay(bar45(64, 48, 19, 4))
    c.lay(bar45(64, 48, 19, 4, -1))


def update_arrow(c):
    c.aa(lambda D: D.rounded_rectangle([61.5 * S, 10 * S, 66.5 * S, 28 * S], 0, fill=255))
    c.lay(coverage(lambda x, y: (y > 26) & (np.abs(x - 64) < 38 - y)))


def badge(sign):
    t = triangle()
    if sign == "!":
        t[70:80, 107:110] = 0
        t[82:85, 107:110] = 0
    else:
        b = glyph("Medium", 19, sign)[3]
        h, w = b.shape
        x, y = round(108.5 - w / 2), 87 - h
        t[y:y + h, x:x + w] = t[y:y + h, x:x + w] * (255 - b) // 255
    return t


def matter(c, cx, cy, n):
    c.put(cx - n // 2, cy - n // 2, np.asarray(MATTER.resize((n, n), Image.LANCZOS)).astype(int))


MATTER = ImageOps.invert(Image.open(os.path.join(HERE, "matter-logo.png")).convert("L"))
BOOT_RING = (51, 34, 22)  # centre and outer radius of the turning ring in the boot logo


def boot_logo():
    a = np.asarray(Image.open(os.path.join(HERE, "boot-logo.png")).convert("L")).astype(int).copy()
    cx, cy, r = BOOT_RING
    yy, xx = np.mgrid[0:H, 0:W]
    a[np.hypot(xx + .5 - cx, yy + .5 - cy) < r + 1.5] = 0
    return a


def icons():
    out = {}
    for m, name in zip("AS123F", ("AUTO", "SLEEP", "LEVEL_1", "LEVEL_2", "LEVEL_3", "FAVORITE")):
        out["MODE_" + name] = drawn(small_mode, m)
        out["MODE_BIG_" + name] = drawn(big_mode, m)
    out["MODE_BIG_RING"] = drawn(lambda c: c.ring(29, 2, 70, 1.5))
    for i, r in enumerate((4, 7, 10)):
        out[f"WIFI_{i}"] = drawn(wifi_arc, r)
    out["WIFI_DOT"] = drawn(wifi_dot)
    # Icons of the top row are drawn at x = 0 and moved into place.
    out["LOCK"] = drawn(lambda c: lock(c, 0, 8, False))
    out["UNLOCK"] = drawn(lambda c: lock(c, 107, 26, False, True))
    out["ION"], out["PLASMA"], out["UV"] = drawn(ion_small), drawn(plasma_small), drawn(uv_small)
    out["BAR"] = drawn(lambda c: c.box(110, 56, 13, 8, 1.5))
    out["LOCK_BIG"] = drawn(lambda c: lock(c, 46, 38, True))
    out["LOCK_BIG_OPEN"] = drawn(lambda c: lock(c, 46, 38, True, True))
    out["LOCK_HOLD"] = drawn(lambda c: hold_lock(c, False))
    out["UNLOCK_HOLD"] = drawn(lambda c: hold_lock(c, True))
    out["SUN"], out["SUN_OFF"] = drawn(sun, False), drawn(sun, True)
    out["SUN_BAR"] = drawn(lambda c: c.box(45, 72, 18, 9, 2))
    out["SPEAKER"], out["SPEAKER_OFF"] = drawn(speaker, 62, 46, 2.1, True), drawn(speaker, 62, 46, 2.1, False)
    out["SOUND_ON"], out["SOUND_OFF"] = drawn(speaker, 60, 36, 1.2, True), drawn(speaker, 63, 36, 1.2, False)
    out["POWER"], out["PAIRING"], out["NETWORK_RESET"] = drawn(power), drawn(pairing, False), drawn(pairing, True)
    out["RESTART"] = drawn(lambda c: c.symbol(64, 36, "\u21bb", 44, "Regular"))
    out["RESTART_SMALL"] = drawn(lambda c: c.symbol(107, 74, "\u21bb", 22, "Regular"))
    out["CANCELLED"] = drawn(cancelled)
    out["FILTER"] = np.asarray(pleated.big()).astype(int)
    out["FILTER_SMALL"] = np.asarray(pleated.small()).astype(int)
    out["FILTER_BAR"] = drawn(lambda c: c.box(61, 16, 9, 64, 2, 255, 1))
    out["UPDATE_ARROW"] = drawn(update_arrow)
    out["UPDATE_BAR"] = drawn(lambda c: c.box(12, 47, 104, 10, 5, 255, 1))
    out["UPDATE_END"] = drawn(lambda c: c.box(15, 50, 12, 4, 2))[:, :17]
    out["BADGE_EDGE"], out["BADGE_ALERT"], out["BADGE_UNKNOWN"] = triangle(1.), badge("!"), badge("?")
    for name, (cx, cy, n) in {"WINDOW": (93, 85, 17), "HOLD": (64, 36, 36), "QR": (107, 15, 20), "CODE": (20, 38, 26),
                              "CODE_21": (16, 38, 24), "NO_SLOT": (52, 42, 62), "IDENTIFY": (64, 47, 54)}.items():
        out["MATTER_" + name] = drawn(matter, cx, cy, n)
    out["IDENTIFY_RING"] = drawn(lambda c: c.ring(22, 6, 84, 2))
    out["BOOT_LOGO"] = boot_logo()
    return out


def hold_lock(c, open_):
    """The padlock inside the ring of a held gesture."""
    x, y, w, h, r = 53, 34, 22, 17, 14
    c.box(x, y, w, h, 2.5, 255, 2)
    ox, top = x + (w - r) // 2 + (9 if open_ else 0), y - 12
    c.aa(lambda D: D.arc((ox * S, top * S, (ox + r) * S - 1, (top + r) * S - 1), 180, 360, fill=255, width=2 * S))
    t = top + r // 2
    c.rect(ox, t, 2, y - t)
    c.rect(ox + r - 2, t, 2, max(2, (y - t) // 2) if open_ else y - t)


def small_fan(a):
    im = Image.fromarray(a.astype("uint8"))
    im = im.crop(im.getbbox())
    q = 40 / max(im.size)
    im = im.resize((round(im.width * q), round(im.height * q)), Image.LANCZOS)
    c = Canvas()
    c.put(64 - im.width // 2, 36 - im.height // 2, np.asarray(im).astype(int))
    return c.a


def pictures(model):
    out = {"FAN": np.asarray(devices.fan(model)).astype(int)}
    out["FAN_SMALL"] = small_fan(out["FAN"])
    if model != "Elite":
        out["DOOR"] = np.asarray(devices.door(model)).astype(int)
    if model in ("4", "4 Pro", "Elite"):
        out["COVER"] = np.asarray(devices.lid(model)).astype(int)
    return out


# ---------------------------------------------------------------- output

def q4(a):
    return (np.clip(a, 0, 255) * 15 + 127) // 255


class Ink:
    """All pictures in one stream, coded with an arithmetic coder (LZMA's range coder with fixed
    probabilities of 8 bits). A pixel is: black or not, then white or not, then four bits of gray.
    What was drawn to the left and above selects the probabilities, see `crates/ink`."""

    def __init__(self):
        self.pictures, self.at = [], None

    def add(self, a):
        self.pictures.append(np.asarray(a))
        return len(self.pictures) - 1

    @staticmethod
    def steps(a):
        """Every bit of a picture with the index of its probability."""
        h, w = a.shape
        rim = np.zeros((h + 1, w + 2), int)
        rim[1:, 1:w + 1] = a
        def level(v):
            return 0 if v == 0 else 1 if v < 8 else 2 if v < 15 else 3
        for y in range(1, h + 1):
            for x in range(1, w + 1):
                v, left, up = int(rim[y, x]), int(rim[y, x - 1]), int(rim[y - 1, x])
                corner, next_ = int(rim[y - 1, x - 1]), int(rim[y - 1, x + 1])
                around = level(left) << 6 | level(up) << 4 | level(corner) << 2 | level(next_)
                yield around, int(v != 0)
                if v:
                    yield 256 + around, int(v == 15)
                    if v != 15:
                        slope, node = min(max(left + up - corner, 0), 15), 1
                        for bit in (v >> 3 & 1, v >> 2 & 1, v >> 1 & 1, v & 1):
                            yield 512 + slope * 16 + node, bit
                            node = node * 2 + bit

    def write(self, path, head):
        bits = [list(self.steps(a)) for a in self.pictures]
        count = [[0, 0] for _ in range(768)]
        for picture in bits:
            for index, bit in picture:
                count[index][bit] += 1
        # The share of zeros, of 256.
        model = [min(max(round(256 * (z + .4) / (z + o + .8)), 1), 255) for z, o in count]
        stream, self.at = bytearray(), []
        for picture in bits:
            self.at.append(len(stream))
            stream += self.encode(picture, model)
        assert len(stream) < 1 << 16
        with open(path, "w", encoding="utf-8") as f:
            f.write(head + "/// The probabilities, see `Decoder`.\n"
                    f"pub static MODEL: [u8; {len(model)}] = {model};\n/// The pictures.\n"
                    f"pub static INK: [u8; {len(stream)}] = {list(stream)};\n")
        print(f"ink.rs: {len(self.pictures)} pictures, {len(stream)} bytes")

    @staticmethod
    def encode(picture, model):
        low, width, size = 0, 0xFFFFFFFF, 32
        for index, bit in picture:
            bound = (width >> 8) * model[index]
            if bit:
                low, width = low + bound, width - bound
            else:
                width = bound
            while width < 1 << 24:
                low, width, size = low << 8, width << 8, size + 8
        # As few bytes as decide, whatever follows them.
        for n in range(size // 8 + 1):
            rest = size - 8 * n
            value = (low + (1 << rest) - 1) >> rest
            if (value + 1 << rest) <= low + width:
                return value.to_bytes(n, "big")
        raise AssertionError


INK = Ink()


def crop(a):
    a = q4(a)
    ys, xs = np.nonzero(a)
    if not len(ys):
        return 0, 0, np.zeros((0, 0), int)
    x, y = int(xs.min()), int(ys.min())
    return x, y, a[y:ys.max() + 1, x:xs.max() + 1]


def bitmap(a):
    x, y, a = crop(a)
    return f"Bitmap {{ x: {x}, y: {y}, pixels: Pixels {{ w: {a.shape[1]}, h: {a.shape[0]}, at: @{INK.add(a)}@ }} }}"


def rust_char(ch):
    return "'\\u{%x}'" % ord(ch) if ord(ch) > 0x7E else f"'{ch}'"


HEAD = """// @generated by crates/ui-3h/assets/gen.py{what}. Do not edit.
#![allow(clippy::unreadable_literal, missing_docs)]
use crate::gfx::{{{use}}};
"""


def placed(lines):
    return re.sub("@(\\d+)@", lambda m: str(INK.at[int(m[1])]), "\n".join(lines) + "\n")


def main():
    out_dir = sys.argv[2] if len(sys.argv) > 2 else OUT
    ink_dir = sys.argv[2] if len(sys.argv) > 2 else os.path.join(OUT, "../../ink/src")
    lines = [HEAD.format(what=" from Inter 4.0 (SIL OFL 1.1), FreeType "
                         + ".".join(map(str, freetype.version())), use="Bitmap, Font, Glyph, Pixels")]
    for name, weight, px, strings in FONTS:
        lines.append(f"/// Inter {weight} {px} px.")
        lines.append(f"pub static {name}: Font = Font {{ glyphs: &[")
        for ch in sorted(set("".join(strings))):
            left, top, adv, a = glyph(weight, px, ch)
            x, y, a = crop(a) if a.size else (0, 0, a)
            assert ord(ch) < 1 << 16
            lines.append(f"    Glyph {{ ch: {rust_char(ch)} as u16, left: {left + x}, top: {top - y}, adv: {adv}, "
                         f"pixels: Pixels {{ w: {a.shape[1]}, h: {a.shape[0]}, at: @{INK.add(a)}@ }} }},")
        lines.append("] };")
    for name, a in icons().items():
        lines.append(f"pub static {name}: Bitmap = {bitmap(a)};")
    lines.append("/// First quarter of a sine, 128 steps, scaled to 16384.")
    sine = [round(16384 * math.sin(math.pi / 2 * i / 128)) for i in range(129)]
    lines.append(f"pub static SINE: [i16; 129] = {sine};")
    assets = lines

    lines = [HEAD.format(what=": our own drawings of the purifiers", use="Bitmap, Pixels"),
             "/// The pictures of one purifier. Only those a firmware names are linked into it.",
             "#[derive(Debug)]",
             "pub struct Art {",
             "    /// Fan, for a blocked fan.", "    pub fan: &'static Bitmap,",
             "    /// The same picture inside a ring.", "    pub fan_small: &'static Bitmap,",
             "    /// Open filter door.", "    pub door: Option<&'static Bitmap>,",
             "    /// Open top cover.", "    pub cover: Option<&'static Bitmap>,",
             "    /// Ionizer switched off and on.", "    pub ion: Option<[&'static Bitmap; 2]>,",
             "    /// Plasma switched off and on.", "    pub plasma: Option<[&'static Bitmap; 2]>,",
             "    /// UV switched off and on.", "    pub uv: Option<[&'static Bitmap; 2]>,", "}"]
    for name, fn in (("ION", ion), ("PLASMA", plasma), ("UV", uv)):
        for on in (False, True):
            lines.append(f"static {name}_{'ON' if on else 'OFF'}: Bitmap = {bitmap(drawn(fn, on))};")
    for model, name in (("3H", "THREE_H"), ("4", "FOUR"), ("4 Pro", "FOUR_PRO"), ("Elite", "ELITE"), ("ZA1", "SMARTMI")):
        have = pictures(model)
        for k, a in have.items():
            lines.append(f"static {name}_{k}: Bitmap = {bitmap(a)};")

        def ref(k):
            return f"Some(&{name}_{k})" if k in have else "None"

        def pair(k, models):
            return f"Some([&{k}_OFF, &{k}_ON])" if model in models else "None"
        lines.append(f"/// {'Smartmi' if model == 'ZA1' else 'Air Purifier ' + model}.")
        lines.append(f"pub static {name}: Art = Art {{ fan: &{name}_FAN, fan_small: &{name}_FAN_SMALL, door: {ref('DOOR')}, "
                     f"cover: {ref('COVER')}, ion: {pair('ION', ('4', '4 Pro'))}, plasma: {pair('PLASMA', ('Elite',))}, "
                     f"uv: {pair('UV', ('Elite',))} }};")
    INK.write(os.path.join(ink_dir, "ink.rs"),
              "// @generated by crates/ui-3h/assets/gen.py: the pixels of all pictures. Do not edit.\n")
    for name, text in (("assets.rs", assets), ("art.rs", lines)):
        with open(os.path.join(out_dir, name), "w", encoding="utf-8") as f:
            f.write(placed(text))


if __name__ == "__main__":
    main()
