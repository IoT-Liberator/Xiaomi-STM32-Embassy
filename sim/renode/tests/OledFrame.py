"""Robot library of display.robot: compares the panel RAM of the Renode SSD1327 model with the
golden screens in sim/renode/golden/ui/.

The goldens are written by `cargo test -p ui-3h --test golden` (UI_GOLDEN_UPDATE=1) from the same
code the firmware runs, so a frame captured in Renode must match its golden pixel for pixel.
Standard library only: the goldens are 8-bit gray PNGs with stored (uncompressed) deflate blocks,
which zlib reads.
"""
import struct
import zlib
from pathlib import Path

from robot.api import logger

GOLDEN = Path(__file__).resolve().parents[1] / 'golden' / 'ui'
WIDTH, HEIGHT = 128, 96
# Ssd1327Model.Snapshot: 8 state bytes, then 128 rows of 64 bytes, two pixels a byte, the even
# column in the high nibble (Ssd1327Model.Gray).
HEADER = 8
ROW_BYTES = 64


def _frame(snapshot):
    data = Path(snapshot).read_bytes()
    ram = data[HEADER:]
    if len(ram) < HEIGHT * ROW_BYTES:
        raise AssertionError(f'snapshot {snapshot} too short: {len(data)} bytes')
    pixels = bytearray()
    for y in range(HEIGHT):
        for x in range(WIDTH):
            b = ram[y * ROW_BYTES + x // 2]
            pixels.append(((b >> 4) if x % 2 == 0 else (b & 15)) * 17)
    return bytes(pixels)


def _golden(name):
    data = (GOLDEN / f'{name}.png').read_bytes()
    pos, idat, size = 8, b'', None
    while pos + 8 <= len(data):
        length, kind = struct.unpack('>I4s', data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + length]
        if kind == b'IHDR':
            size = struct.unpack('>II', body[:8])
        elif kind == b'IDAT':
            idat += body
        pos += 12 + length
    if size != (WIDTH, HEIGHT):
        raise AssertionError(f'golden {name}: size {size}')
    raw = zlib.decompress(idat)
    stride = WIDTH + 1
    return b''.join(raw[y * stride + 1:(y + 1) * stride] for y in range(HEIGHT))


def _png(pixels):
    raw = b''.join(b'\0' + pixels[y * WIDTH:(y + 1) * WIDTH] for y in range(HEIGHT))

    def chunk(kind, body):
        return struct.pack('>I', len(body)) + kind + body + struct.pack('>I', zlib.crc32(kind + body))

    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', WIDTH, HEIGHT, 8, 0, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))


def frame_should_match_golden(snapshot, name):
    """Fail unless the snapshot shows golden `name` exactly; the frame is saved next to the
    snapshot as a PNG for review either way."""
    frame = _frame(snapshot)
    out = Path(snapshot).with_suffix('.png')
    out.write_bytes(_png(frame))
    golden = _golden(name)
    diff = sum(1 for a, b in zip(frame, golden) if a != b)
    logger.info(f'{name}: {diff} pixels differ; frame saved as {out}')
    if diff:
        raise AssertionError(f'display: frame differs from golden {name} in {diff} pixels ({out})')


def _region(pixels, x0, y0, x1, y1):
    return bytes(pixels[y * WIDTH + x] for y in range(int(y0), int(y1) + 1)
                 for x in range(int(x0), int(x1) + 1))


def frame_region_should_match_golden(snapshot, name, x0, y0, x1, y1):
    """Fail unless the rectangle (corners inclusive) shows what golden `name` shows there."""
    frame = _frame(snapshot)
    Path(snapshot).with_suffix('.png').write_bytes(_png(frame))
    diff = sum(1 for a, b in zip(_region(frame, x0, y0, x1, y1),
                                 _region(_golden(name), x0, y0, x1, y1)) if a != b)
    if diff:
        raise AssertionError(f'display: region ({x0},{y0})-({x1},{y1}) differs from golden {name} '
                             f'in {diff} pixels')


def frame_region_lit_pixels(snapshot, x0, y0, x1, y1):
    """Pixels above black in the rectangle (corners inclusive)."""
    return sum(1 for p in _region(_frame(snapshot), x0, y0, x1, y1) if p)


def frame_lit_pixels(snapshot):
    """Pixels above black in the 128x96 window."""
    return sum(1 for p in _frame(snapshot) if p)


def frames_should_differ(first, second):
    if _frame(first) == _frame(second):
        raise AssertionError('display: the two frames are the same')
