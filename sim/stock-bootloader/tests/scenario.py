"""Shared scenario helpers. Every run made through here is also checked against S9."""
import re
import struct
from pathlib import Path

from stockboot import image
from stockboot.flash import BASE
from stockboot.host import Host
from stockboot.machine import Machine

MCU = Path(__file__).resolve().parents[3] / 'mcu'
SOURCE = ''.join((MCU / f).read_text() for f in (
    'boards/board-3h/src/boot_attempt.rs', 'crates/purifier-core/src/boot.rs'))


def constant(name):
    match = re.search(r'pub const ' + name + r':\s*u\d+\s*=\s*(0x[\da-fA-F_]+|[\d_]+)\s*;', SOURCE)
    assert match, f'missing boot-attempt constant {name}'
    return int(match.group(1).replace('_', ''), 0)


RECORD_ADDR, MAGIC, LIMIT = (constant(n) for n in ('RECORD_ADDR', 'MAGIC', 'LIMIT'))


def encode(count):
    return MAGIC << 16 | count << 8 | (~count & 0xFF)


VEC = 0x0800C200
SECTOR = {0x08008000: 2, 0x0800C000: 3, 0x08010000: 4, 0x08020000: 5, 0x08040000: 6, 0x08060000: 7}
PRIMARY_SECTORS, STAGING_SECTORS, FLAG_SECTOR = [3, 4, 5], [6, 7], [2]
MARK = {0x11: 'P', 0x22: 'S', 0x33: 'L', 0x44: 'T', 0xFF: '-'}
OFFER = b'down update_fw\r'
BIG = 3_000_000_000


def app(marker, length=0x2000):
    return image.synthetic_app(VEC, marker, length)


P = app(0x11)
S = app(0x22, 0x3000)
SYNTH_ENTRY = VEC + 8
T = app(0x44, 0x3000)


def corrupt(slot):
    out = bytearray(slot)
    out[0x400] ^= 0xFF
    return bytes(out)


def crc_zero(slot):
    return b'\0\0\0\0' + slot[4:]


def with_length(slot, length):
    """Header length forced to ``length`` without fixing the CRC field."""
    return slot[:4] + struct.pack('<I', length) + slot[8:]


def machine(boot, flag, primary, secondary, host=None, **kw):
    kw.setdefault('tick_scale', 50)
    return Machine(image.build_flash(boot, flag, primary, secondary), host=host, **kw)


def erased(events):
    return [SECTOR[e.address] for e in events if e.kind == 'erase']


def programmed(events, lo, hi):
    return sum(e.size for e in events if e.kind == 'program' and lo <= e.address < hi)


def flag_writes(events):
    return [e.value for e in events if e.kind == 'program' and e.address == image.FLAG]


KNOWN = {'P': P, 'S': S, 'T': T}


def which(m, base=image.PRIMARY):
    """Name of the known image that the slot holds byte for byte ('-' = slot start erased, '?' = other)."""
    data = m.flash_bytes()[base - BASE:]
    for name, img in KNOWN.items():
        if data[:len(img)] == img:
            return name
    return '-' if data[:0x400] == b'\xff' * 0x400 else '?'


def flag(m):
    return m.flash_bytes()[image.FLAG - BASE]


def assert_s9(m):
    """S9: nothing in the bootloader's own sectors is ever erased or programmed, and in the
    flag sector only the flag byte is programmed."""
    for e in m.flash.events:
        assert not e.protected, 'flash %s inside sectors 0-1 at %08X' % (e.kind, e.address)
        if e.kind in ('program', 'rejected') and e.size < 0x4000 and e.address < 0x0800C000:
            assert e.address == image.FLAG and e.size == 1   # sector 2: the flag byte only, attempts included
    assert m.flash_bytes()[:0x8000] == bytes(m.boot_image)


def assert_exact(m):
    """Every program stored exactly the value written and none was rejected, so the guest can
    never have read flash contents that differ from the model."""
    assert m.flash.inexact == 0 and not [e for e in m.flash.events if e.kind == 'rejected']


def follow(m, max_boots=6, max_units=BIG, exact=True, keep_ram=False):
    """Run, rebooting after every reset request (and after a modelled power cut).
    Returns (list of (Outcome, events) per boot, verdict)."""
    boots, seen = [], set()
    verdict = 'MAX_BOOTS'
    while len(boots) < max_boots:
        out = m.run(max_units)
        events = list(m.boot_events())
        boots.append((out, events))
        if out.kind == 'APP_ENTERED':
            entry = struct.unpack_from('<I', m.flash_bytes(), image.PRIMARY - BASE + 0x204)[0]
            assert out.pc == entry & ~1, 'entered somewhere other than the primary reset vector'
        if out.kind == 'POWER_CUT':
            m.cut_after_flash_events = None
        elif out.kind != 'RESET_REQUESTED':
            verdict = out.kind
            break
        else:
            key = (m.flash_hash(), tuple((e.kind, e.address) for e in events))
            if key in seen:
                verdict = 'RESET_LOOP'
                break
            seen.add(key)
        m.reboot(keep_ram=keep_ram and out.kind != 'POWER_CUT')
    assert_s9(m)
    if exact:
        assert_exact(m)
    return boots, verdict


def request_update(m):
    """Do to the flash model what the stock app's update entry was measured to do
    (UM::test_stock_app_update_entry_erases_sector_2_and_writes_flag_1): unlock, erase sector 2,
    program 0x01 at the flag address, lock."""
    from stockboot import flash as fl
    m.flash_bytes()
    f = m.flash
    f.write_reg(0x04, fl.KEY1)
    f.write_reg(0x04, fl.KEY2)
    f.write_reg(0x10, fl.SER | (2 << 3) | fl.STRT)
    f.write_reg(0x10, fl.PG)
    f.program(image.FLAG, 1, 0x01)
    f.write_reg(0x10, fl.LOCK)
    assert f.data[image.FLAG - BASE] == 1 and f.cr & fl.LOCK


def silent():
    return Host(poll_reply=None)


def elf_symbol_in_image(path, name, packed):
    """Find an ELF32 function and check its bytes match the packed slot."""
    data = Path(path).read_bytes()
    assert data[:6] == b'\x7fELF\x01\x01', 'expected little-endian ELF32'
    shoff = struct.unpack_from('<I', data, 32)[0]
    entsize, count = struct.unpack_from('<HH', data, 46)
    sections = [struct.unpack_from('<10I', data, shoff + i * entsize) for i in range(count)]
    for section in sections:
        if section[1] != 2:  # SHT_SYMTAB
            continue
        strings = sections[section[6]]
        names = data[strings[4]:strings[4] + strings[5]]
        for off in range(section[4], section[4] + section[5], section[9]):
            name_off, value, size, info, _, index = struct.unpack_from('<IIIBBH', data, off)
            end = names.find(b'\0', name_off)
            if names[name_off:end] != name.encode():
                continue
            assert info & 15 == 2 and 0 < index < len(sections) and size > 0
            code = sections[index]
            address = value & ~1
            start = code[4] + address - code[3]
            slot_off = address - image.PRIMARY
            assert 0 <= slot_off and slot_off + size <= len(packed)
            assert data[start:start + size] == packed[slot_off:slot_off + size], 'ELF and packed image differ'
            return value
    raise AssertionError('missing ELF symbol ' + name)
