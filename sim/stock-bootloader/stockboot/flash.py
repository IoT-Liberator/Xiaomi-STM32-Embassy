"""Flash controller model. Operations are synchronous in virtual time."""
from dataclasses import dataclass

BASE = 0x08000000
SIZE = 0x80000
BOOT_END = 0x08008000          # first address outside the bootloader code sectors 0-1
REGS = 0x40023c00
SECTOR_SIZES = (0x4000,) * 4 + (0x10000,) + (0x20000,) * 3
KEY1, KEY2 = 0x45670123, 0xcdef89ab
LOCK = 1 << 31
PG, SER, STRT = 1, 2, 1 << 16
EOP, PGSERR = 1, 1 << 7

@dataclass(frozen=True)
class Event:
    kind: str
    address: int
    size: int
    value: int | None
    time: int
    pc: int
    protected: bool

class Flash:
    def __init__(self, data):
        if len(data) != SIZE:
            raise ValueError('flash image must be exactly 512 KiB')
        self.data = bytearray(data)
        self.cr = LOCK
        self.sr = 0
        self._key = False
        self.inexact = 0         # programs whose stored result differs from the written value
        self.other = {}          # ACR, OPTCR...: plain read-back
        self.events = []
        self.protected_ranges = []

    def read_reg(self, offset):
        return {0x0c: self.sr, 0x10: self.cr}.get(offset, self.other.get(offset, 0))

    def _event(self, kind, address, size, value, time, pc):
        protected = address < BASE + 0x8000 and address + size > BASE
        event = Event(kind, address, size, value, time, pc, protected)
        self.events.append(event)
        if protected:
            self.protected_ranges.append(event)

    def write_reg(self, offset, value, time=0, pc=0):
        if offset == 4:
            if value == KEY1:
                self._key = True
            elif value == KEY2 and self._key:
                self.cr &= ~LOCK
                self._key = False
            else:
                self._key = False
        elif offset == 0x0c:
            self.sr &= ~value
        elif offset == 0x10:
            if self.cr & LOCK:
                if value & STRT and value & SER:     # erase request while locked: record the attempt
                    sector = (value >> 3) & 15
                    if sector < len(SECTOR_SIZES):
                        self._event('rejected', BASE + sum(SECTOR_SIZES[:sector]), SECTOR_SIZES[sector], sector, time, pc)
                return
            self.cr = value
            if value & STRT and value & SER:
                sector = (value >> 3) & 15
                if sector >= len(SECTOR_SIZES):
                    self.sr |= PGSERR
                else:
                    start = sum(SECTOR_SIZES[:sector])
                    size = SECTOR_SIZES[sector]
                    self.data[start:start + size] = b'\xff' * size
                    self._event('erase', BASE + start, size, sector, time, pc)
                    self.sr |= EOP
                self.cr &= ~STRT
        else:
            self.other[offset] = value

    def program(self, address, size, value, time=0, pc=0):
        if address < BASE or address + size > BASE + SIZE:
            raise ValueError('out of range')
        if self.cr & LOCK or not self.cr & PG:
            self.sr |= PGSERR
            self.inexact += 1
            self._event('rejected', address, size, value, time, pc)
            return
        offset = address - BASE
        incoming = value.to_bytes(size, 'little')
        old = self.data[offset:offset + size]
        if any((a & b) != b for a, b in zip(old, incoming)):
            self.sr |= PGSERR
            self.inexact += 1        # the cell did not take the value the guest wrote
        self.data[offset:offset + size] = bytes(a & b for a, b in zip(old, incoming))
        self._event('program', address, size, value, time, pc)
        self.sr |= EOP
