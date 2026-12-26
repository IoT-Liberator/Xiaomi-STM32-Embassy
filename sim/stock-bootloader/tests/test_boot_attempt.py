"""Exercise the boot-attempt stage alone and through the bootloader."""
import struct

import pytest
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_MEM_WRITE
from unicorn.arm_const import (UC_ARM_REG_PC, UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_PRIMASK,
                               UC_ARM_REG_R4, UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_R7,
                               UC_ARM_REG_R8, UC_ARM_REG_R9, UC_ARM_REG_R10, UC_ARM_REG_R11)
from stockboot import image
from stockboot.host import ACK, CRC_REQ, Host
from scenario import (BIG, LIMIT, OFFER, PRIMARY_SECTORS, RECORD_ADDR, STAGING_SECTORS,
                      assert_exact, assert_loader_sectors_untouched, encode, erased, flag, flag_writes, machine,
                      programmed, silent, record, record_bytes, start_until_stack_replaced, assert_silent_recovery)

@pytest.mark.parametrize('initial,returned,expected', [
    (0, False, 1), (0xFFFFFFFF, False, 1),
    (encode(2) ^ 1, False, 1), (0x12345678, False, 1),
    (encode(0), False, 1), (encode(1), False, 2), (encode(LIMIT - 1), False, LIMIT),
    (encode(LIMIT), True, 0), (encode(LIMIT + 1), False, 1), (encode(255), False, 1),
])
def test_the_attempt_counter_rises_and_returns_to_the_loader_at_its_limit(packed_image, initial, returned, expected):
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.mem_map(0x08000000, 0x80000)
    uc.mem_write(image.PRIMARY, packed_image)
    uc.mem_map(0x20000000, 0x40000)
    uc.mem_map(0xE000E000, 0x1000)
    uc.mem_write(RECORD_ADDR, struct.pack('<I', initial))
    uc.mem_write(0xE000E010, struct.pack('<I', 5))
    uc.mem_write(0xE000ED08, struct.pack('<I', 0x0800C200))
    regs = (UC_ARM_REG_R4, UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_R7,
            UC_ARM_REG_R8, UC_ARM_REG_R9, UC_ARM_REG_R10, UC_ARM_REG_R11)
    for i, reg in enumerate(regs):
        uc.reg_write(reg, 0xAABB0000 + i)
    uc.reg_write(UC_ARM_REG_SP, 0x20000400)
    uc.reg_write(UC_ARM_REG_LR, 0x08000101)
    sp, pc = struct.unpack_from('<II', packed_image, 0x200)
    writes = []
    uc.hook_add(UC_HOOK_MEM_WRITE, lambda u, a, addr, size, value, data: writes.append((addr, value, size)))
    for _ in range(300):
        uc.emu_start(pc | 1, 0xFFFFFFFF, count=1)
        pc = uc.reg_read(UC_ARM_REG_PC)
        if pc == 0x08000100 or uc.reg_read(UC_ARM_REG_SP) == sp:
            break
    else:
        pytest.fail('stage did not stop within 300 instructions')
    assert (pc == 0x08000100) == returned
    assert struct.unpack('<I', uc.mem_read(RECORD_ADDR, 4))[0] == encode(expected)
    expected_writes = [(RECORD_ADDR, encode(expected), 4)]
    if returned:
        expected_writes += [(0xE000ED08, 0x08000000, 4), (0xE000E010, 7, 4)]
    assert writes == expected_writes
    assert uc.reg_read(UC_ARM_REG_PRIMASK) == (0 if returned else 1)
    assert struct.unpack('<I', uc.mem_read(0xE000ED08, 4))[0] == (0x08000000 if returned else 0x0800C200)
    assert struct.unpack('<I', uc.mem_read(0xE000E010, 4))[0] == (7 if returned else 5)
    if returned:
        assert uc.reg_read(UC_ARM_REG_SP) == 0x20000400
        assert [uc.reg_read(r) for r in regs] == [0xAABB0000 + i for i in range(8)]


@pytest.mark.stock
@pytest.mark.parametrize('initial', [record_bytes(2) + bytes(12), bytes(range(16))],
                         ids=['valid-record', 'arbitrary-pattern'])
@pytest.mark.parametrize('flag_value', [0, 1], ids=['direct-handoff', 'silent-window'])
def test_bootloader_does_not_touch_the_record(boot, packed_image, initial, flag_value):
    host = silent()
    m = machine(boot, flag_value, packed_image, b'', host=host)
    m.uc.mem_write(RECORD_ADDR, initial)
    out = m.run(BIG)
    if flag_value:
        assert out.kind == 'RESET_REQUESTED' and host.lines == [b'get_down'] * 100
        assert erased(m.boot_events()) == [2] and flag_writes(m.boot_events()) == [0]
        assert bytes(m.uc.mem_read(RECORD_ADDR, 16)) == initial
        m.reboot(keep_ram=True)
        assert bytes(m.uc.mem_read(RECORD_ADDR, 16)) == initial
        out = m.run(BIG)
    assert out.kind == 'APP_ENTERED'
    assert out.pc == struct.unpack_from('<I', packed_image, 0x204)[0] & ~1
    assert bytes(m.uc.mem_read(RECORD_ADDR, 16)) == initial
    assert_loader_sectors_untouched(m)
    assert_exact(m)


@pytest.mark.stock
def test_the_loader_gets_its_window_after_three_unhealthy_boots(boot, packed_image):
    host = silent()
    m = machine(boot, 0, packed_image, b'', host=host, stop_at_app=False)
    for count in range(1, 4):
        start_until_stack_replaced(m, packed_image)
        assert record(m) == record_bytes(count)
        m.reboot(keep_ram=True)
        assert record(m) == record_bytes(count)

    # No hook on RAM writes here: with one, even if it does nothing, Unicorn 2.1.4 runs the bootloader
    # differently. test_the_attempt_counter_rises_and_returns_to_the_loader_at_its_limit lists every write of the stage for this record.
    # Hooks belong to a particular Unicorn instance, so install this one after the last reset.
    assert_silent_recovery(m, packed_image, host)

    m.reboot(keep_ram=True)
    assert record(m) == record_bytes(0)
    start_until_stack_replaced(m, packed_image)
    assert record(m) == record_bytes(1)
    assert_loader_sectors_untouched(m)


@pytest.mark.stock
def test_window_reached_through_the_stage_installs_an_offered_image(boot, packed_image):
    # Add unused padding to make a distinct, complete XMODEM image; reseal the slot header.
    new_image = bytearray(packed_image)
    new_image.extend(b'\xff' * (128 - len(new_image) % 128))
    struct.pack_into('<II', new_image, 0, image.crc(new_image[8:]), len(new_image))
    new_image = bytes(new_image)
    assert new_image != packed_image and image.parse_header(new_image)[0] != image.parse_header(packed_image)[0]
    host = Host(poll_reply=OFFER, image=new_image)
    m = machine(boot, 0, packed_image, b'', host=host, stop_at_app=False)
    m.uc.mem_write(RECORD_ADDR, record_bytes(LIMIT))
    out = m.run(BIG)
    assert out.kind == 'RESET_REQUESTED' and host.done and host.crc_mode
    assert host.polls == 1 and host.sent_blocks == len(new_image) // 128 and host.resent == 0
    assert host.rx_log == [CRC_REQ] + [ACK] * (len(new_image) // 128 + 1)
    assert record(m) == record_bytes(0)
    assert erased(m.boot_events()) == [2] + STAGING_SECTORS + [2]
    assert flag_writes(m.boot_events()) == [0xFF, 0] and flag(m) == 0
    assert programmed(m.boot_events(), image.SECONDARY, image.FLASH_BASE + image.FLASH_SIZE) == len(new_image)
    assert programmed(m.boot_events(), image.PRIMARY, image.SECONDARY) == 0
    offset = image.SECONDARY - image.FLASH_BASE
    assert m.flash_bytes()[offset:offset + len(new_image)] == new_image
    assert_loader_sectors_untouched(m)
    assert_exact(m)

    m.reboot(keep_ram=True)
    assert record(m) == record_bytes(0)
    m.stop_at_app = True
    out = m.run(BIG)
    assert out.kind == 'APP_ENTERED' and out.pc == struct.unpack_from('<I', new_image, 0x204)[0] & ~1
    assert erased(m.boot_events()) == PRIMARY_SECTORS
    assert programmed(m.boot_events(), image.PRIMARY, image.SECONDARY) == len(new_image)
    offset = image.PRIMARY - image.FLASH_BASE
    assert m.flash_bytes()[offset:offset + len(new_image)] == new_image and flag(m) == 0
    assert_loader_sectors_untouched(m)
    assert_exact(m)
