"""Shared scenario helpers. `follow` also checks that a run leaves the bootloader's sectors alone."""
import re
import struct
from pathlib import Path

import pytest
from unicorn import UC_HOOK_MEM_WRITE
from unicorn.arm_const import UC_ARM_REG_PC, UC_ARM_REG_SP

from stockboot import image
from stockboot.flash import BASE
from stockboot.host import Host
from stockboot.machine import Machine

MCU = Path(__file__).resolve().parents[3] / 'mcu'
SOURCE = ''.join((MCU / f).read_text() for f in (
    'boards/purifier-boards/src/boot/boot_attempt.rs', 'crates/purifier-core/src/boot.rs'))


def constant(name):
    match = re.search(r'pub const ' + name + r':\s*u\d+\s*=\s*(0x[\da-fA-F_]+|[\d_]+)\s*;', SOURCE)
    assert match, f'missing boot-attempt constant {name}'
    return int(match.group(1).replace('_', ''), 0)


RECORD_ADDR, MAGIC, LIMIT = (constant(n) for n in ('RECORD_ADDR', 'MAGIC', 'LIMIT'))


def encode(count):
    return MAGIC << 16 | count << 8 | (~count & 0xFF)


VEC = 0x0800C200
SECTOR = {0x08008000: 2, 0x0800C000: 3, 0x08010000: 4, 0x08020000: 5, 0x08040000: 6, 0x08060000: 7}
PRIMARY_SECTORS, STAGING_SECTORS = [3, 4, 5], [6, 7]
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


def assert_loader_sectors_untouched(m):
    """Nothing in the bootloader's own sectors is ever erased or programmed, and in the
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
    assert_loader_sectors_untouched(m)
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


def record_bytes(count):
    return struct.pack('<I', encode(count))


def record(m):
    return bytes(m.uc.mem_read(RECORD_ADDR, 4))


def start_until_stack_replaced(m, packed_image):
    """Stop at hand-off, then step only as far as the application's stack switch."""
    m.stop_at_app = True
    out = m.run(BIG)
    reset = struct.unpack_from('<I', packed_image, 0x204)[0]
    assert out.kind == 'APP_ENTERED' and out.pc == reset & ~1
    sp = struct.unpack_from('<I', packed_image, 0x200)[0]
    assert m.uc.reg_read(UC_ARM_REG_SP) != sp
    m.stop_at_app = False
    for _ in range(300):
        pc = m.uc.reg_read(UC_ARM_REG_PC)
        m._last_block = (None, 0)
        m.uc.emu_start(pc | 1, 0xFFFFFFF0, count=1)
        if m.uc.reg_read(UC_ARM_REG_SP) == sp:
            return
    pytest.fail('application did not replace the stack within 300 instructions')


def assert_silent_recovery(m, packed_image, host):
    """Check that the loader reopens its update window and clears the attempt record."""
    app_flash_writes = []

    def observe_flash(uc, access, address, size, value, _):
        pc = uc.reg_read(UC_ARM_REG_PC)
        if image.PRIMARY <= pc < image.PRIMARY + len(packed_image):
            app_flash_writes.append((pc, address, size, value))

    m.uc.hook_add(UC_HOOK_MEM_WRITE, observe_flash, begin=image.FLASH_BASE,
                  end=image.FLASH_BASE + image.FLASH_SIZE - 1)
    first_poll_records = []
    on_line = host._on_line

    def observe_poll(usart, line):
        if line == b'get_down' and not first_poll_records:
            first_poll_records.append(record(m))
        on_line(usart, line)

    host._on_line = observe_poll
    m.stop_at_app = False
    out = m.run(BIG)
    assert out.kind == 'RESET_REQUESTED'
    assert host.lines == [b'get_down'] * 100 and host.polls == 100
    assert first_poll_records == [record_bytes(0)] and record(m) == record_bytes(0)
    assert erased(m.boot_events()) == [2] and flag_writes(m.boot_events()) == [0] and flag(m) == 0
    assert not app_flash_writes
    assert not [e for e in m.boot_events()
                if e.kind in ('erase', 'program', 'rejected')
                and image.PRIMARY <= e.pc < image.PRIMARY + len(packed_image)]
    assert_loader_sectors_untouched(m)
    assert_exact(m)
