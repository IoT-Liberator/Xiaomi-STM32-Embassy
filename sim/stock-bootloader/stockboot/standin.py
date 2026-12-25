"""The stand-in images of ``sim/standin``: found, loaded from their ELF files, packed.

The stand-in bootloader is our own code written from docs/STOCK_BOOTLOADER.md. It
takes the place of the stock bootloader where the private capture is not available (CI), and
``tests/test_standin.py`` holds it to the same test bodies as the stock one.
"""
import os
import struct
from pathlib import Path

from . import image

BOOT_NAME, APP_NAME = 'boot-standin', 'stock-app-standin'
DEFAULT_DIR = Path(__file__).resolve().parents[2] / 'standin/target/thumbv7em-none-eabihf/release'


def directory(environ=None):
    """(path, configured). ``AP3H_STANDIN_DIR`` names the build directory; a configured directory
    that lacks the images is a failure for the caller to report, never a skip."""
    env = os.environ if environ is None else environ
    configured = env.get('AP3H_STANDIN_DIR')
    return (Path(configured), True) if configured else (DEFAULT_DIR, False)


def flat(elf: bytes, base: int, size: int) -> tuple[bytes, int]:
    """(contents, end of the last segment): the file-backed load segments of a little-endian ELF32 inside [base, base + size), at
    their physical addresses; everything else reads 0xFF like erased flash."""
    if elf[:6] != b'\x7fELF\x01\x01':
        raise ValueError('expected a little-endian ELF32')
    phoff, = struct.unpack_from('<I', elf, 28)
    phentsize, phnum = struct.unpack_from('<HH', elf, 42)
    out = bytearray(b'\xff' * size)
    end = 0
    for index in range(phnum):
        kind, offset, _, paddr, filesz = struct.unpack_from('<5I', elf, phoff + index * phentsize)
        if kind != 1 or filesz == 0:
            continue
        if paddr < base or paddr + filesz > base + size:
            raise ValueError('segment at %08X leaves the region' % paddr)
        out[paddr - base:paddr - base + filesz] = elf[offset:offset + filesz]
        end = max(end, paddr - base + filesz)
    if not end:
        raise ValueError('no loadable segment')
    return bytes(out), end


def bootloader(elf: bytes) -> bytes:
    """Sectors 0-1 as the stand-in bootloader fills them."""
    return flat(elf, image.FLASH_BASE, 0x8000)[0]


def slot(elf: bytes) -> bytes:
    """A slot image (docs/IMAGE_FORMAT.md) of an application linked at the primary
    slot's vector address: 0x200 header bytes, the code, padding to the shortest length the
    bootloader copies, CRC and length."""
    body, end = flat(elf, image.PRIMARY + 0x200, 0x34000 - 0x200)
    length = max(0x200 + end, 0x1001)
    length += -length % 4
    out = bytearray(b'\xff' * 0x200 + body[:length - 0x200])
    struct.pack_into('<I', out, 4, length)
    struct.pack_into('<I', out, 0, image.crc(bytes(out[8:])))
    if not struct.unpack_from('<I', out)[0]:
        raise ValueError('a CRC field of zero switches the integrity check off')
    return bytes(out)
