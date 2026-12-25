"""What the stock bootloader does at power-on, measured by running it unmodified.

Slots are synthetic images built by ``stockboot.image``; only sectors 0-1 come from the
private capture. Expected values below are measurements frozen as regression data.
"""
import struct

import pytest

from stockboot import image
from stockboot.machine import Machine
from scenario import (BIG, P, PRIMARY_SECTORS, S, SYNTH_ENTRY, app, assert_loader_sectors_untouched, corrupt, crc_zero,
                      erased, flag, flag_writes, follow, machine, programmed, silent, which, with_length)

pytestmark = pytest.mark.stock


def test_stock_slots_boot_the_stock_app(stock_flash):
    m = Machine(stock_flash)
    out = m.run()
    reset = struct.unpack_from('<I', stock_flash, 0xC204)[0]
    assert out.kind == 'APP_ENTERED' and out.pc == reset & ~1
    assert m.flash.events == []
    assert_loader_sectors_untouched(m)


@pytest.mark.parametrize('value', [0x01, 0x5A, 0x80, 0xFF])
def test_any_nonzero_flag_enters_update_mode_then_clears_it(boot, value):
    host = silent()
    m = machine(boot, value, P, P, host=host)
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and len(boots) == 2
    assert host.polls == 100                         # the update window: 100 polls, no more
    assert erased(boots[0][1]) == [2] and flag_writes(boots[0][1]) == [0]
    assert boots[1][1] == [] and flag(m) == 0 and which(m) == 'P'


def test_zero_flag_boots_without_polling_the_host(boot):
    host = silent()
    m = machine(boot, 0, P, P, host=host)
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and len(boots) == 1 and boots[0][0].pc == SYNTH_ENTRY
    assert host.polls == 0 and host.lines == [] and m.flash.events == []


PRIMARIES = {'valid': P, 'corrupt': corrupt(P), 'erased': b'', 'crc0': crc_zero(corrupt(P))}
SECONDARIES = {'same': None, 'valid-other': S, 'corrupt-other': corrupt(S), 'erased': b'', 'crc0': crc_zero(S)}
BOOT_P = ('APP_ENTERED', 'P', [[]])
COPY_S = ('APP_ENTERED', 'S', [PRIMARY_SECTORS])
BOOT_UNCHECKED = ('APP_ENTERED', '?', [[]])        # the corrupt, CRC-field-zero image is left as it was and entered
BRICK = ('RESET_LOOP', '-', [PRIMARY_SECTORS, PRIMARY_SECTORS])
# (primary, secondary) -> (verdict, image left in the primary slot, sectors erased per boot)
EXPECTED = {
    ('valid', 'same'): BOOT_P, ('valid', 'valid-other'): COPY_S, ('valid', 'corrupt-other'): BOOT_P,
    ('valid', 'erased'): BOOT_P, ('valid', 'crc0'): BOOT_P,
    # SURPRISE: a primary that fails its CRC is erased, and without a valid, different secondary
    # the bootloader then resets for ever, erasing three sectors on every pass.
    ('corrupt', 'same'): BRICK, ('corrupt', 'valid-other'): COPY_S, ('corrupt', 'corrupt-other'): BRICK,
    ('corrupt', 'erased'): BRICK, ('corrupt', 'crc0'): BRICK,
    ('erased', 'same'): BRICK, ('erased', 'valid-other'): COPY_S, ('erased', 'corrupt-other'): BRICK,
    ('erased', 'erased'): BRICK, ('erased', 'crc0'): BRICK,
    # SURPRISE: a CRC field of zero disables the check; the payload here is corrupt and still runs.
    ('crc0', 'same'): BOOT_UNCHECKED, ('crc0', 'valid-other'): COPY_S, ('crc0', 'corrupt-other'): BOOT_UNCHECKED,
    ('crc0', 'erased'): BOOT_UNCHECKED, ('crc0', 'crc0'): BOOT_UNCHECKED,
}


@pytest.mark.parametrize('pname,sname', sorted(EXPECTED))
def test_each_pair_of_slots_boots_copies_or_loops(boot, pname, sname):
    primary = PRIMARIES[pname]
    secondary = primary if SECONDARIES[sname] is None else SECONDARIES[sname]
    host = silent()
    m = machine(boot, 0, primary, secondary, host=host)
    boots, verdict = follow(m)
    got = (verdict, which(m), [erased(ev) for _, ev in boots])
    assert got == EXPECTED[(pname, sname)]
    if got[1] == '?':
        assert m.flash_bytes()[0xC000:0xC000 + len(primary)] == primary
    assert host.polls == 0                           # flag 0: never an update window, whatever happens
    assert flag(m) == 0 and all(2 not in erased(ev) for _, ev in boots)
    if verdict == 'APP_ENTERED' and got[1] == 'S':
        assert programmed(boots[0][1], image.PRIMARY, image.SECONDARY) == len(S)
        assert which(m, image.SECONDARY) == 'S'      # the copy leaves staging in place


def test_reset_loop_wears_three_sectors_per_pass_and_never_ends(boot):
    m = machine(boot, 0, b'', b'')
    boots, verdict = follow(m, max_boots=12, max_units=BIG)
    assert verdict == 'RESET_LOOP'
    m2 = machine(boot, 0, b'', b'')
    for _ in range(12):                              # twelve consecutive passes, all identical
        out = m2.run()
        assert out.kind == 'RESET_REQUESTED' and erased(m2.boot_events()) == PRIMARY_SECTORS
        m2.reboot()


def test_corrupt_primary_heals_from_identical_staging_on_second_boot(boot):
    # Equal CRC fields suppress the copy on the first boot; the erase of the bad primary makes
    # the fields differ, so the second boot copies. This is the stock self-heal path.
    m = machine(boot, 0, corrupt(P), P)
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and which(m) == 'P'
    assert [(o.kind, erased(ev)) for o, ev in boots] == [
        ('RESET_REQUESTED', PRIMARY_SECTORS), ('APP_ENTERED', PRIMARY_SECTORS)]
    assert m.flash_bytes()[0xC000:0xC000 + len(P)] == P


@pytest.mark.parametrize('length,ok', [(0x0FFF, False), (0x1000, True), (0x1001, True), (0x33FFF, True), (0x34000, True)])
def test_a_primary_image_needs_at_least_0x1000_bytes(boot, length, ok):
    slot = app(0x33, length) if ok else with_length(app(0x33, 0x1001), length)
    m = machine(boot, 0, slot, slot)
    boots, verdict = follow(m)
    assert (verdict == 'APP_ENTERED') == ok


@pytest.mark.parametrize('length', [0, 0x0FFF, 0x74000, 0xFFFFFFFF])
def test_zero_crc_field_boots_even_with_an_invalid_length(boot, length):
    slot = with_length(crc_zero(P), length)
    m = machine(boot, 0, slot, b'')
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and len(boots) == 1 and m.flash.events == []


@pytest.mark.parametrize('level', [0x0000, 0xFFFF])
def test_no_gpio_input_level_changes_the_flag_zero_path(boot, level):
    # Q5: every GPIO input reads all-low or all-high; the flag-zero path must not open the window.
    host = silent()
    m = machine(boot, 0, P, P, host=host, gpio_idr=level)
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and host.polls == 0 and m.flash.events == []
    assert m.idr_reads == []                         # in fact no GPIO input is read at all before hand-off


def test_gpio_inputs_are_not_read_in_the_update_window_either(boot):
    m = machine(boot, 1, P, P, host=silent(), gpio_idr=0xFFFF)
    follow(m)
    assert m.idr_reads == []


@pytest.mark.parametrize('length,copied', [(0x1000, False), (0x1001, True)])
def test_secondary_length_lower_bound_is_exclusive(boot, length, copied):
    other = app(0x22, length)
    m = machine(boot, 0, P, other)
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED'
    assert m.flash_bytes()[0xC000:0xC000 + len(other)] == other if copied else which(m) == 'P'


def test_oversize_staging_image_destroys_both_slots(boot):
    # SURPRISE / HAZARD: the length check allows up to 0x74000 but the primary slot is 0x34000.
    # A CRC-valid staging image longer than that is copied over the start of staging itself.
    big = app(0x22, 0x38000)
    m = machine(boot, 0, P, big)
    boots, verdict = follow(m, max_boots=4, exact=False)   # it programs cells that are not erased
    assert verdict == 'RESET_LOOP' and m.flash.inexact > 0
    assert m.flash_bytes()[0x40000:0x40000 + len(big)] != big
    assert which(m) == '-'


def test_bootloader_never_touches_the_watchdog(boot):
    for flag_value, host in ((0, None), (1, silent())):
        m = machine(boot, flag_value, P, P, host=host)
        follow(m)
        assert m.iwdg == [] and 'IWDG' not in m.touched and 'WWDG' not in m.touched


def test_the_application_starts_on_the_loaders_stack_and_clocks(boot):
    m = machine(boot, 0, P, P)
    out = m.run()
    h = out.handoff
    assert out.kind == 'APP_ENTERED' and h['vtor'] == 0x0800C200 and m.vtor_writes[-1] == 0x0800C200
    # The stack pointer is NOT loaded from the application's vector table: it is still the
    # bootloader's own stack, a few words below its initial value.
    assert h['sp'] != struct.unpack_from('<I', P, 0x200)[0]
    assert m.reset_sp - 0x40 <= h['sp'] < m.reset_sp
    assert h['lr'] & ~1 == 0x08003E06                # entered by a call, so it could return
    assert h['primask'] == 0 and not h['in_handler']
    assert h['systick_ctrl'] == 0x5                  # counting, core clock, interrupt off
    assert h['irq_enables'] == [15, 57, 58, 70]      # NVIC lines left enabled
    assert h['rcc_pllcfgr'] == 0x22400E08 and h['rcc_cfgr'] & 0x3 == 0x2      # PLL from HSE, selected
    assert h['rcc_apb2enr'] & (1 << 4) and h['rcc_apb1enr'] & (1 << 17)       # USART1, USART2 clocked
    assert h['flash_locked'] and h['iwdg_keys'] == []
    u1, u2 = m.usart[0x40011000], m.usart[0x40004400]
    assert u1.regs[0x08] == 0x1E6 and u2.regs[0x08] == 0xF3 and u1.regs[0x0C] & 0x2000
    assert len(u2.tx) == 0x18 + 0x16 + 0x17 and len(u1.tx) == 0   # three status lines, debug UART only


def test_peripherals_touched_are_the_modelled_set(boot):
    m = machine(boot, 1, P, P, host=silent())
    follow(m)
    assert set(m.touched) == {'DMA2', 'EXTI', 'FLASH', 'GPIOA', 'GPIOB', 'GPIOC', 'PWR', 'RCC', 'SCS',
                              'SYSCFG', 'USART1', 'USART2'}


def _trace(m):
    out = m.run()
    return out.kind, out.pc, m.flash_hash(), [(e.kind, e.address, e.value) for e in m.flash.events], bytes(m.usart[0x40004400].tx)


def test_a_boot_is_deterministic_and_independent_of_ram_contents(boot):
    args = (boot, 0, corrupt(P), S)
    a, b = _trace(machine(*args)), _trace(machine(*args))
    c = _trace(machine(*args, ram_fill=0xA5))
    assert a == b == c


def test_busy_loop_fast_forward_does_not_change_the_result(boot):
    args = (boot, 0, P, S)
    fast = _trace(machine(*args, tick_scale=1))
    slow_m = machine(*args, tick_scale=1, fast_delay=False)
    slow = _trace(slow_m)
    assert fast == slow and slow_m.delays == []
