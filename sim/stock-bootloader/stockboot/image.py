"""Construct synthetic slot images; no stock firmware is embedded here."""
import struct

FLASH_BASE = 0x08000000
FLASH_SIZE = 0x80000
PRIMARY = 0x0800C000
SECONDARY = 0x08040000
FLAG = 0x08008000

def crc(data: bytes) -> int:
    table = []
    for byte in range(256):
        value = byte
        for _ in range(8):
            value = (value >> 1) ^ (0xEDB88320 if value & 1 else 0)
        table.append(value)
    value = 0
    for byte in data:
        value = (value >> 8) ^ table[(value ^ byte) & 0xff]
    return value

def parse_header(slot: bytes) -> tuple[int, int]:
    if len(slot) < 8:
        raise ValueError('slot header is truncated')
    return struct.unpack_from('<II', slot)

def synthetic_app(vector_base: int, marker: int, length: int = 0x1001, returns: bool | str = False) -> bytes:
    if length < 0x20A or not 0 <= marker <= 255:
        raise ValueError('image too short or marker out of range')
    result = bytearray([marker]) * length
    # A valid SRAM stack, reset vector and a self-branch authored for this test.
    struct.pack_into('<II', result, 0x200, 0x20020000, (vector_base + 8) | 1)
    # Either `b .` or, for the returning variant, `bx lr`: both hand-assembled here.
    result[0x208:0x20a] = bytes((0x70, 0x47)) if returns else bytes((0xfe, 0xe7))
    if returns == 'restore':
        # Our own hand-assembled Thumb: VTOR = 0x08000000; SYST_CSR |= TICKINT; bx lr.
        code = (0x4805, 0x4906, 0x6001, 0x4806, 0x6801, 0x2202, 0x4311, 0x6001, 0x4770)
        struct.pack_into('<9H', result, 0x208, *code)
        struct.pack_into('<III', result, 0x220, 0xE000ED08, 0x08000000, 0xE000E010)
    struct.pack_into('<II', result, 0, crc(result[8:]), length)
    return bytes(result)

def build_flash(bootloader_bytes: bytes, flag: int, primary: bytes, secondary: bytes) -> bytes:
    if len(bootloader_bytes) != 0x8000 or not 0 <= flag <= 255:
        raise ValueError('expected 32 KiB bootloader and byte flag')
    if len(primary) > SECONDARY - PRIMARY or len(secondary) > FLASH_BASE + FLASH_SIZE - SECONDARY:
        raise ValueError('slot exceeds available flash')
    flash = bytearray(b'\xff' * FLASH_SIZE)
    flash[:len(bootloader_bytes)] = bootloader_bytes
    flash[FLAG - FLASH_BASE] = flag
    for address, slot in ((PRIMARY, primary), (SECONDARY, secondary)):
        offset = address - FLASH_BASE
        flash[offset:offset + len(slot)] = slot
    return bytes(flash)
