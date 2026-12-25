"""Validate a generated slot image and its stock bootloader hand-off."""
import struct

import pytest
from unicorn import UC_HOOK_MEM_WRITE
from unicorn.arm_const import UC_ARM_REG_PC, UC_ARM_REG_SP, UC_ARM_REG_PRIMASK

from stockboot import image
from stockboot.machine import RAM_BASE, RAM_SIZE
from scenario import (P, PRIMARY_SECTORS, RECORD_ADDR, assert_exact, assert_loader_sectors_untouched, erased, follow,
                      machine, programmed)


def test_the_header_has_the_length_of_the_file(packed_image):
    _, length = image.parse_header(packed_image)
    assert length == len(packed_image)
    assert 0x1000 < length <= 0x34000


def test_the_header_has_the_crc_of_the_content(packed_image):
    crc, _ = image.parse_header(packed_image)
    assert crc != 0 and image.crc(packed_image[8:]) == crc


def test_stack_and_reset_point_into_ram_and_image(packed_image):
    sp, reset = struct.unpack_from('<II', packed_image, 0x200)
    assert 0x20000000 < sp <= 0x20040000 and sp % 4 == 0
    assert reset & 1 and image.PRIMARY + 0x208 <= (reset & ~1) < image.PRIMARY + len(packed_image)


@pytest.mark.stock
def test_the_primary_image_is_entered_without_flash_writes(boot, packed_image):
    m = machine(boot, 0, packed_image, b'')
    boots, verdict = follow(m)
    reset = struct.unpack_from('<I', packed_image, 0x204)[0]
    assert verdict == 'APP_ENTERED' and len(boots) == 1
    assert boots[0][0].pc == reset & ~1
    assert boots[0][0].handoff['vtor'] == 0x0800C200
    assert erased(m.flash.events) == [] and programmed(m.flash.events, image.PRIMARY, image.SECONDARY) == 0
    assert m.flash.events == []
    assert_loader_sectors_untouched(m)


@pytest.mark.stock
def test_staged_image_is_installed_and_entered(boot, packed_image):
    assert P != packed_image
    assert image.parse_header(P)[0] != image.parse_header(packed_image)[0]
    m = machine(boot, 0, P, packed_image)
    boots, verdict = follow(m)
    assert erased(boots[0][1]) == PRIMARY_SECTORS
    assert programmed(boots[0][1], image.PRIMARY, image.SECONDARY) == len(packed_image)
    reset = struct.unpack_from('<I', packed_image, 0x204)[0]
    assert verdict == 'APP_ENTERED' and boots[-1][0].pc == reset & ~1
    assert m.flash_bytes()[0xC000:0xC000 + len(packed_image)] == packed_image
    assert_loader_sectors_untouched(m)
    assert_exact(m)


@pytest.mark.stock
def test_application_restores_stack_before_ram_write(boot, packed_image):
    m = machine(boot, 0, packed_image, b'')
    out = m.run()
    sp = struct.unpack_from('<I', packed_image, 0x200)[0]
    reset = struct.unpack_from('<I', packed_image, 0x204)[0]
    assert out.kind == 'APP_ENTERED' and out.pc == reset & ~1
    assert out.handoff['sp'] != sp
    assert_loader_sectors_untouched(m)
    assert not m.flash.events
    writes = []
    hook = m.uc.hook_add(UC_HOOK_MEM_WRITE, lambda uc, access, address, size, value, _: writes.append(address),
                         begin=RAM_BASE, end=RAM_BASE + RAM_SIZE - 1)
    m.stop_at_app = False
    try:
        for _ in range(300):
            pc = m.uc.reg_read(UC_ARM_REG_PC)
            m.uc.emu_start(pc | 1, 0xFFFFFFF0, count=1)
            assert all(a == RECORD_ADDR for a in writes), 'unexpected RAM write before SP restored'
            if m.uc.reg_read(UC_ARM_REG_SP) == sp:
                break
        else:
            pytest.fail('initial SP was not restored within 300 instructions')
    finally:
        m.uc.hook_del(hook)


RESETS = (0x40023810, 0x40023814, 0x40023818, 0x40023820, 0x40023824)
ENABLES = {0x40023830: 0, 0x40023834: 0, 0x40023838: 0, 0x40023840: 0x400, 0x40023844: 0x8000}
RCC_CR, RCC_PLLCFGR, RCC_CFGR, RCC_CIR, FLASH_ACR = 0x40023800, 0x40023804, 0x40023808, 0x4002380C, 0x40023C00
SYST_CSR, VTOR_REG, ICPR = 0xE000E010, 0xE000ED08, 0xE000E280
STACK_TOP_USE = 0x100


class Startup:
    """Single-steps our image after the hand-off and records what it does."""

    def __init__(self, boot, packed_image, stuck_on_pll=False):
        self.m = m = machine(boot, 0, packed_image, b'')
        out = m.run()
        assert out.kind == 'APP_ENTERED'
        assert m.irq_enables and m.reg.get(SYST_CSR, 0) != 0      # the hand-off state is not already clean
        self.sp = struct.unpack_from('<I', packed_image, 0x200)[0]
        self.flash_events, self.watchdog = list(m.flash.events), list(m.iwdg)
        self.writes, self.ram_writes, self.pcs = [], [], []
        self._write, self._read = m._write_reg, m._read_reg
        m._write_reg = self._observe_write
        if stuck_on_pll:
            # The clock switch never takes effect: SWS keeps reporting the PLL.
            m._read_reg = lambda a: (self._read(a) & ~0xC) | 0x8 if a == RCC_CFGR else self._read(a)
        self._hook = m.uc.hook_add(UC_HOOK_MEM_WRITE, self._observe_ram, begin=RAM_BASE, end=RAM_BASE + RAM_SIZE - 1)
        m.stop_at_app = False

    def masked(self):
        return self.m.uc.reg_read(UC_ARM_REG_PRIMASK) & 1

    def _observe_write(self, addr, value, pc):
        self.writes.append((addr, value, pc, self.masked()))
        self._write(addr, value, pc)

    def _observe_ram(self, uc, access, address, size, value, user_data):
        self.ram_writes.append((address, size, self.masked()))

    def step(self, limit, done):
        for _ in range(limit):
            pc = self.m.uc.reg_read(UC_ARM_REG_PC)
            self.pcs.append(pc)
            # Single-stepping reports each 2-byte instruction as a block twice; do not let the
            # machine's branch-to-self detector take that for a hang.
            self.m._last_block = (None, 0)
            self.m.uc.emu_start(pc | 1, 0xFFFFFFF0, count=1)
            if done():
                return True
        return False

    def close(self):
        self.m.uc.hook_del(self._hook)
        self.m._write_reg, self.m._read_reg = self._write, self._read

    def released(self):
        idx = [i for i, w in enumerate(self.writes) if w[0] in RESETS and w[1] == 0]
        return max(idx) if len({self.writes[i][0] for i in idx}) == len(RESETS) else None

    def cleaned(self):
        last = self.released()
        return last is not None and all(
            any(a == ICPR + 4 * word and v == 0xFFFFFFFF for a, v, _, _ in self.writes[last + 1:]) for word in range(4))

    def outside_stack(self):
        return [w for w in self.ram_writes if not (self.sp - STACK_TOP_USE <= w[0] and w[0] + w[1] <= self.sp) and w[0] != RECORD_ADDR]

    def assert_common(self):
        m, writes = self.m, self.writes
        assert m.flash.events == self.flash_events
        # The clean-up over, the application starts the watchdog: unlock, start, feed.
        started = [key for _, _, key in m.iwdg[len(self.watchdog):]]
        assert m.iwdg[:len(self.watchdog)] == self.watchdog
        assert started in ([], [0x5555, 0xCCCC, 0xAAAA])
        assert_loader_sectors_untouched(m)
        # Until RAM is initialised the firmware stays on the slot's start-up vector table (main selects the
        # run-time table), and every register write happens with interrupts masked.
        assert not any(a == VTOR_REG for a, _, _, _ in writes), 'the vector table was changed before RAM initialisation'
        assert writes and all(w[3] for w in writes), 'an application register write happened with interrupts unmasked'
        # Of the watchdogs only its own is written: 3 s of the 32 kHz clock. Backup domain, RCC_CSR and flash
        # key/status/control/option registers stay untouched.
        watchdog = [(a - 0x40003000, v) for a, v, _, _ in writes if 0x40003000 <= a < 0x40003400]
        assert watchdog in ([], [(0, 0x5555), (4, 3), (8, 3000), (0, 0xCCCC), (0, 0xAAAA)])
        assert not any(a in (0x40023870, 0x40023874, 0x40023C04, 0x40023C08,
                                                              0x40023C0C, 0x40023C10, 0x40023C14)
                       for a, _, _, _ in writes)
        assert m.irq_enables == set() and m.reg.get(SYST_CSR, 0) == 0
        for reg in RESETS:
            assert any(a == reg and v == 0xFFFFFFFF for a, v, _, _ in writes), hex(reg)
            assert m.reg.get(reg, 0) == 0
        for reg, value in ENABLES.items():
            assert m.reg.get(reg) == value, hex(reg)
        assert any(a == RCC_CIR and v == 0x00BF0000 for a, v, _, _ in writes)
        assert self.cleaned()


@pytest.mark.stock
def test_first_instruction_after_the_handoff_masks_interrupts(boot, packed_image):
    s = Startup(boot, packed_image)
    try:
        assert not s.masked()       # the bootloader hands off with interrupts enabled
        s.step(1, lambda: True)
        assert s.masked(), 'the reset entry must mask interrupts with its first instruction'
        assert not s.writes and not s.ram_writes
    finally:
        s.close()


def test_slot_vector_table_is_the_start_up_table(packed_image):
    """Every entry the bootloader's VTOR selects is a start-up stub: the reset entry, one stub for all
    requests, one for all faults, or zero. No run-time handler (they differ per line) is reachable through it."""
    words = struct.unpack_from('<113I', packed_image, 0x200)
    requests = set(words[11:13]) | {words[14]} | set(words[15:])
    faults = set(words[2:7])
    assert len(requests) == 1 and len(faults) == 1 and requests != faults
    assert words[7:11] == (0, 0, 0, 0) and words[13] == 0
    stubs = {words[1]} | requests | faults
    assert len(stubs) == 3 and all(w & 1 and image.PRIMARY <= (w & ~1) < image.PRIMARY + len(packed_image)
                                   for w in stubs)
    assert max(stubs) - min(stubs) < 0x80


@pytest.mark.stock
def test_application_cleans_up_the_handoff_state(boot, packed_image):
    s = Startup(boot, packed_image)
    try:
        assert s.step(20_000, s.cleaned), 'hand-off clean-up did not complete within 20000 instructions'
        assert s.masked() and not s.outside_stack()
        # Interrupts stay masked until RAM initialisation has started (they are unmasked in main).
        assert s.step(2_000, s.outside_stack), 'RAM initialisation did not start'
        assert all(masked for _, _, masked in s.ram_writes)
    finally:
        s.close()
    s.assert_common()
    m = s.m
    assert m.reg.get(RCC_CFGR, 0) == 0
    cr = m.reg.get(RCC_CR, 0)
    assert cr & 1 and cr & ((1 << 26) | (1 << 24) | (1 << 19) | (1 << 18) | (1 << 16)) == 0
    assert m.reg.get(RCC_PLLCFGR, 0) == 0x24003010
    assert [v for a, v, _, _ in s.writes if a == FLASH_ACR] == [0]


@pytest.mark.stock
def test_application_does_not_start_when_the_clock_switch_fails(boot, packed_image):
    s = Startup(boot, packed_image, stuck_on_pll=True)
    try:
        assert s.step(40_000, lambda: False) is False
        assert s.masked() and not s.outside_stack(), 'the firmware went on to RAM initialisation'
    finally:
        s.close()
    s.assert_common()
    m = s.m
    # A system reset was requested (the emulator does not perform it, so the core then waits
    # in a small loop); the working clock was left alone.
    assert any(a == 0xE000ED0C and v & 0xFFFF0004 == 0x05FA0004 for a, v, _, _ in s.writes), \
        'no system reset request'
    assert max(s.pcs[-1000:]) - min(s.pcs[-1000:]) < 16
    assert m.reg.get(RCC_CR, 0) & (1 << 24) and m.reg.get(RCC_PLLCFGR, 0) != 0x24003010
    assert not any(a == FLASH_ACR for a, _, _, _ in s.writes)
