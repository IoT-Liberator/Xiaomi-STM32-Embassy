"""Fault entry behavior of the packed image and its runtime handlers."""
import struct

import pytest
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_MEM_WRITE
from unicorn.arm_const import UC_ARM_REG_PC, UC_ARM_REG_PRIMASK

from scenario import (BIG, RECORD_ADDR, assert_exact, assert_loader_sectors_untouched, encode, erased, flag,
                      flag_writes, machine, silent)
from stockboot import image
from test_boot_attempt import record, record_bytes, start_until_stack_replaced
from test_packed_image import Startup


@pytest.mark.parametrize('exception', range(2, 7))
def test_early_fault_entry_requests_a_reset(packed_image, exception):
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.mem_map(0x08000000, 0x80000)
    uc.mem_write(image.PRIMARY, packed_image)
    uc.mem_map(0xE000E000, 0x1000)
    writes = []
    uc.hook_add(UC_HOOK_MEM_WRITE, lambda u, a, addr, size, value, data: writes.append((addr, value, size)))
    pc = struct.unpack_from('<I', packed_image, 0x200 + 4 * exception)[0]
    pcs = []
    for _ in range(20):
        uc.emu_start(pc | 1, 0xFFFFFFFF, count=1)
        pc = uc.reg_read(UC_ARM_REG_PC)
        pcs.append(pc)
    assert writes == [(0xE000ED0C, 0x05FA0004, 4)]
    assert uc.reg_read(UC_ARM_REG_PRIMASK) == 1
    assert len(set(pcs[-5:])) == 1


def runtime_ready(boot, packed_image):
    startup = Startup(boot, packed_image)
    try:
        assert startup.step(100_000, lambda: 0x0800C400 in startup.m.vtor_writes), 'runtime VTOR not selected'
    finally:
        startup.close()
    return startup.m


def enter_handler(m, packed_image, exception, word=None, budget=2_000_000):
    if word is not None:
        m.uc.mem_write(RECORD_ADDR, struct.pack('<I', word))
    # Model an enabled channel and counter before entering any handler.
    m.reg[0x40000C00] = 1
    m.reg[0x40000C20] = 0x10
    m._pc = struct.unpack_from('<I', packed_image, 0x400 + 4 * exception)[0] | 1
    # Direct entry exercises handler code in the emulator's current mode, not exception stacking.
    writes, ram = [], []
    original = m._write_reg
    def observe(address, value, pc):
        writes.append((address, value))
        original(address, value, pc)
    m._write_reg = observe
    hook = m.uc.hook_add(UC_HOOK_MEM_WRITE, lambda u, a, addr, size, value, data: ram.append(addr),
                         begin=0x20000000, end=0x20000FFF)
    try:
        outcome = m.run(budget)
    finally:
        m._write_reg = original
        m.uc.hook_del(hook)
    return outcome, writes, ram


def assert_timer_stopped(m, writes, reset, minimum_stops=1):
    cr1, ccer, aircr = 0x40000C00, 0x40000C20, 0xE000ED0C
    timer_controls = [(i, a, v) for i, (a, v) in enumerate(writes) if a in (ccer, cr1)]
    assert all(not (v & (0x10 if a == ccer else 1)) for _, a, v in timer_controls)
    # Each stop clears CC2E before clearing CEN.
    assert len(timer_controls) >= 2 * minimum_stops
    assert [a for _, a, _ in timer_controls] == [ccer, cr1] * (len(timer_controls) // 2)
    assert not m.reg.get(ccer, 0) & 0x10 and not m.reg.get(cr1, 0) & 1
    if reset:
        reset_index = next(i for i, (a, _) in enumerate(writes) if a == aircr)
        timer = [i for i, (a, _) in enumerate(writes) if 0x40000C00 <= a < 0x40001000]
        assert timer and max(timer) < reset_index


@pytest.mark.stock
@pytest.mark.parametrize('exception', [2, 3])
@pytest.mark.parametrize('count', [0, 1, 2, 3])
def test_fault_stops_the_fan_then_resets(boot, packed_image, exception, count):
    m = runtime_ready(boot, packed_image)
    out, writes, ram = enter_handler(m, packed_image, exception, encode(count))
    assert out.kind == 'RESET_REQUESTED'
    assert m.uc.reg_read(UC_ARM_REG_PRIMASK) == 1
    assert_timer_stopped(m, writes, reset=True)
    assert not m.flash.events and record(m) == record_bytes(count) and not ram


@pytest.mark.stock
@pytest.mark.parametrize('exception', [2, 3])
@pytest.mark.parametrize('word', [0x12345678])
def test_fault_with_a_damaged_record_halts(boot, packed_image, exception, word):
    m = runtime_ready(boot, packed_image)
    # Machine time counts halfwords in executed blocks; 300,000 units allow multiple
    # 16,000-cycle delay loops and their stop writes without an unbounded run.
    out, writes, ram = enter_handler(m, packed_image, exception, word, budget=300_000)
    assert out.kind == 'LIMIT'
    assert not any(a == 0xE000ED0C for a, _ in writes)
    assert_timer_stopped(m, writes, reset=False, minimum_stops=5)
    assert not ram


def existing_machine_until_runtime(m, packed_image):
    """Continue a retained-RAM boot through RAM initialization to the runtime VTOR."""
    start_until_stack_replaced(m, packed_image)
    previous_writes = len(m.vtor_writes)
    for _ in range(100_000):
        pc = m.uc.reg_read(UC_ARM_REG_PC)
        # A single-step can otherwise trigger the machine's branch-to-self detector.
        m._last_block = (None, 0)
        m.uc.emu_start(pc | 1, 0xFFFFFFF0, count=1)
        if 0x0800C400 in m.vtor_writes[previous_writes:]:
            return
    pytest.fail('runtime VTOR not selected within 100000 instructions')


@pytest.mark.stock
def test_three_faulting_starts_reach_the_loader_window(boot, packed_image):
    host = silent()
    m = machine(boot, 0, packed_image, b'', host=host, stop_at_app=False)
    for count in range(1, 4):
        existing_machine_until_runtime(m, packed_image)
        assert record(m) == record_bytes(count)
        # The record is the one the stage wrote; this helper call leaves it alone.
        out, writes, ram = enter_handler(m, packed_image, 3)
        assert out.kind == 'RESET_REQUESTED'
        assert m.uc.reg_read(UC_ARM_REG_PRIMASK) == 1
        assert_timer_stopped(m, writes, reset=True)
        assert record(m) == record_bytes(count)
        assert not ram and not m.boot_events()
        assert_loader_sectors_untouched(m)
        assert_exact(m)
        m.reboot(keep_ram=True)
        assert record(m) == record_bytes(count)

    # Watch the fourth entry and the loader's own flag operations separately.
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

    m.reboot(keep_ram=True)
    assert record(m) == record_bytes(0)
    start_until_stack_replaced(m, packed_image)
    assert record(m) == record_bytes(1)
    assert_loader_sectors_untouched(m)
    assert_exact(m)
