"""Run the packed application's update entry under the stock bootloader."""
import os
from pathlib import Path

import pytest

from scenario import (BIG, OFFER, PRIMARY_SECTORS, STAGING_SECTORS, app, assert_exact,
                      assert_loader_sectors_untouched, elf_symbol_in_image, erased, flag, flag_writes, follow,
                      programmed, silent)
from stockboot import flash, image
from stockboot.host import Host
from stockboot.machine import Outcome
from test_packed_image import Startup
from test_boot_attempt import record, record_bytes

pytestmark = pytest.mark.stock


@pytest.fixture
def entry_address(packed_image):
    default = (Path(__file__).resolve().parents[3] /
               'mcu/target/mb3/thumbv7em-none-eabihf/release/purifier')
    path = Path(os.environ.get('AP3H_PACKED_ELF', str(default)))
    if not path.is_file():
        if 'AP3H_PACKED_ELF' in os.environ:
            pytest.fail('configured packed ELF is absent', pytrace=False)
        pytest.skip('SKIP: packed ELF absent (run cargo xtask pack)')
    return elf_symbol_in_image(path, 'update_entry_enter', packed_image)


def ready(boot, packed_image, entry_address):
    startup = Startup(boot, packed_image)
    try:
        assert startup.step(20_000, startup.cleaned), 'startup cleanup did not finish'
        assert startup.step(2_000, startup.outside_stack), 'RAM initialisation did not start'
    finally:
        startup.close()
    m = startup.m
    assert not m.flash.events
    m._pc = entry_address | 1
    return m


def check_entry_events(m):
    assert [(e.kind, e.address, e.size, e.value) for e in m.flash.events] == [
        ('erase', image.FLAG, 0x4000, 2), ('program', image.FLAG, 1, 1)]
    assert_loader_sectors_untouched(m)
    assert_exact(m)


def test_our_entry_does_the_stock_flag_protocol_and_the_loader_opens_its_window(boot, packed_image, entry_address):
    m = ready(boot, packed_image, entry_address)
    assert record(m) != record_bytes(0)
    assert m.run(BIG).kind == 'RESET_REQUESTED'
    assert record(m) == record_bytes(0)
    check_entry_events(m)
    m.host = silent()
    m.stop_at_app = True
    m.reboot()
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and m.host.polls == 100 and flag(m) == 0
    assert erased(boots[0][1]) == [2] and flag_writes(boots[0][1]) == [0]
    assert m.flash_bytes()[0xC000:0xC000 + len(packed_image)] == packed_image


def test_an_image_offered_after_our_entry_is_installed(boot, packed_image, entry_address):
    m = ready(boot, packed_image, entry_address)
    assert m.run(BIG).kind == 'RESET_REQUESTED'
    check_entry_events(m)
    offered = app(0x22, 0x3000)
    m.host = Host(poll_reply=OFFER, image=offered)
    m.stop_at_app = True
    m.reboot()
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and m.host.polls and m.host.done
    assert erased(boots[0][1]) == [2] + STAGING_SECTORS + [2]
    assert programmed(boots[0][1], image.SECONDARY, image.SECONDARY + 0x40000) == len(offered)
    assert erased(boots[1][1]) == PRIMARY_SECTORS
    assert programmed(boots[1][1], image.PRIMARY, image.SECONDARY) == len(offered)
    assert m.flash_bytes()[0xC000:0xC000 + len(offered)] == offered
    assert m.flash_bytes()[0x40000:0x40000 + len(offered)] == offered


@pytest.mark.parametrize('cut,expected_flag,polls', [(0, 0, 0), (1, 0xFF, 100), (2, 1, 100)])
def test_a_power_cut_during_our_entry_leaves_a_bootable_unit(boot, packed_image, entry_address, cut, expected_flag, polls):
    m = ready(boot, packed_image, entry_address)
    if cut:
        m.cut_after_flash_events = cut
        assert m.run(BIG).kind == 'POWER_CUT'
    else:
        write = m._write_reg

        def cut_before_erase(address, value, pc):
            if address == flash.REGS + 0x10 and value & flash.SER and value & flash.STRT:
                m._stop = Outcome('POWER_CUT', pc, 'before erase')
                m.uc.emu_stop()
            else:
                write(address, value, pc)

        m._write_reg = cut_before_erase
        try:
            assert m.run(BIG).kind == 'POWER_CUT'
        finally:
            m._write_reg = write
    assert flag(m) == expected_flag
    assert len(m.flash.events) == cut
    if cut == 2:
        check_entry_events(m)
    m.cut_after_flash_events = None
    m.host = silent()
    m.stop_at_app = True
    m.reboot()
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and m.host.polls == polls and flag(m) == 0
    if cut:
        assert erased(boots[0][1]) == [2] and flag_writes(boots[0][1]) == [0]
    else:
        assert boots[0][1] == []
    assert m.flash_bytes()[0xC000:0xC000 + len(packed_image)] == packed_image
