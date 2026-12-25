import struct
from stockboot.evidence import Absent, Found, Misconfigured, locate, RELATIVE_IMAGE
from stockboot.image import crc, synthetic_app, build_flash, FLASH_SIZE

def test_the_capture_is_found_absent_or_misconfigured(tmp_path):
    assert isinstance(locate(tmp_path, {'AP3H_EVIDENCE_SEARCH': '0'}), Absent)
    assert isinstance(locate(tmp_path, {'AP3H_EVIDENCE_DIR': str(tmp_path / 'missing')}), Misconfigured)
    image = tmp_path / RELATIVE_IMAGE
    image.parent.mkdir(parents=True)
    image.write_bytes(b'example')
    assert locate(tmp_path, {'AP3H_EVIDENCE_DIR': str(tmp_path)}) == Found(image)
    assert locate(tmp_path, {'AP3H_STOCK_FLASH': str(image)}) == Found(image)

def test_a_synthetic_image_has_a_valid_header():
    slot = synthetic_app(0x0800c200, 42)
    checksum, size = struct.unpack_from('<II', slot)
    assert size == len(slot)
    assert checksum == crc(slot[8:])
    assert struct.unpack_from('<I', slot, 0x204)[0] == 0x0800c209
    assert len(build_flash(bytes(0x8000), 0, slot, slot)) == FLASH_SIZE

def test_the_crc_agrees_with_a_bitwise_one():
    # Independent bit-at-a-time implementation of the specified CRC.
    payload = b'123456789'
    value = 0
    for byte in payload:
        value ^= byte
        for _ in range(8):
            value = (value >> 1) ^ (0xedb88320 if value & 1 else 0)
    assert crc(payload) == value

def test_the_flash_clears_bits_when_unlocked_and_erases_a_sector():
    from stockboot.flash import Flash, BASE, KEY1, KEY2, EOP, PGSERR
    f = Flash(bytes([255]) * 0x80000)
    f.program(BASE, 1, 0)
    assert f.data[0] == 255
    f.write_reg(4, KEY1)
    f.write_reg(4, KEY2)
    f.write_reg(0x10, 1)
    f.program(BASE, 1, 0x55)
    f.program(BASE, 1, 0xff)
    assert f.data[0] == 0x55 and f.sr & PGSERR
    assert [e.kind for e in f.protected_ranges] == ['rejected', 'program', 'program'] and f.inexact == 2
    f.write_reg(0x0c, EOP | PGSERR)
    f.write_reg(0x10, 2 | (1 << 16))
    assert f.data[0] == 255 and f.events[-1].size == 0x4000


def test_system_reset_retains_all_ram_but_power_cycle_does_not():
    from stockboot.machine import Machine, RAM_BASE, RAM_SIZE
    from stockboot import image
    m = Machine(image.build_flash(bytes(0x8000), 0, b'', b''), ram_fill=0xA5)
    m.uc.mem_write(RAM_BASE, b'\x12\x34')
    m.uc.mem_write(RAM_BASE + RAM_SIZE - 2, b'\x56\x78')
    before = bytes(m.uc.mem_read(RAM_BASE, RAM_SIZE))
    m.reboot(keep_ram=True)
    assert bytes(m.uc.mem_read(RAM_BASE, RAM_SIZE)) == before
    m.reboot()
    assert bytes(m.uc.mem_read(RAM_BASE, RAM_SIZE)) == b'\xA5' * RAM_SIZE
