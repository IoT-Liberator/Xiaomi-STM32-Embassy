"""The stand-in bootloader of ``sim/standin`` against the stock one.

The stand-in takes the stock bootloader's place where the private capture is not available:
on CI, and in the end-to-end update scenarios (docs/END_TO_END_SIMULATION.md).
It is held to the stock bootloader's behaviour in three ways:

1. ``test_stock_test_body_holds_for_the_standin`` runs the bodies of the tests that pin the stock
   bootloader down (``test_boot_decision.py``, ``test_update_mode.py``) on the stand-in, unchanged.
   Those bodies pass on the stock bootloader when the capture is present; here they must pass
   on the stand-in, with or without it. Bodies that assert addresses inside the stock image or
   its clock and debug output are listed in ``STOCK_ONLY`` with the reason.
2. The ``test_the_standin_*`` tests state, for the stand-in, the documented facts those excluded
   bodies cover (window timing, hand-off state).
3. ``test_the_standin_behaves_like_the_stock_bootloader`` runs one scenario on both and
   compares everything the other processor and the flash can observe. It needs the capture and
   skips without it.

Nothing here prints or stores bytes of the stock image: comparisons are on our own synthetic
images, on counts, addresses and hashes.
"""
import hashlib
import re
import struct

import pytest

import test_boot_decision as bd
import test_update_mode as um
from scenario import (BIG, OFFER, P, S, T, SYNTH_ENTRY, app, assert_exact, assert_loader_sectors_untouched, corrupt, erased,
                      flag, flag_writes, follow, machine, request_update, silent, which)
from stockboot import image
from stockboot.host import Host

# Bodies that cannot hold for anything but the stock image, and why.
STOCK_ONLY = {
    'test_window_is_100_polls_about_105_ms_of_waiting_plus_a_busy_loop_each':
        'asserts the address and iteration count of the stock busy loop; see test_the_standin_polls_100_times_and_resets',
    'test_the_application_starts_on_the_loaders_stack_and_clocks':
        'asserts a return address inside the stock image, its PLL setting and its debug text; '
        'see test_the_standin_starts_the_application_as_the_loader_does',
    'test_peripherals_touched_are_the_modelled_set':
        'the stand-in touches fewer peripherals (no PWR, SYSCFG, EXTI, DMA set-up)',
    'test_busy_loop_fast_forward_does_not_change_the_result':
        'about the emulator fast-forwarding the stock busy loop',
    'test_stock_slots_boot_the_stock_app': 'runs the captured slots',
    'test_stock_app_update_entry_erases_sector_2_and_writes_flag_1': 'runs the stock application',
}


def _bodies():
    cases = []
    for module in (bd, um):
        for name, function in sorted(vars(module).items()):
            if not name.startswith('test_') or not callable(function) or name in STOCK_ONLY:
                continue
            arguments = function.__code__.co_varnames[:function.__code__.co_argcount]
            assert arguments[0] == 'boot', name + ': decide whether it applies to the stand-in'
            marks = [m for m in getattr(function, 'pytestmark', []) if m.name == 'parametrize']
            if not marks:
                cases.append(pytest.param(function, {}, id=name))
                continue
            assert len(marks) == 1
            names = [n.strip() for n in marks[0].args[0].split(',')]
            for index, values in enumerate(marks[0].args[1]):
                values = values if len(names) > 1 else (values,)
                cases.append(pytest.param(function, dict(zip(names, values)), id='%s[%d]' % (name, index)))
    return cases


def test_the_exclusions_name_existing_tests():
    known = {n for module in (bd, um) for n in vars(module) if n.startswith('test_')}
    assert set(STOCK_ONLY) <= known


@pytest.mark.parametrize('body,arguments', _bodies())
def test_stock_test_body_holds_for_the_standin(standin_boot, body, arguments):
    body(standin_boot, **arguments)


# ------------------------------------------------------------------ what the excluded bodies cover
def test_the_standin_polls_100_times_and_resets(standin_boot):
    """Section 5: exactly 100 polls, a reply waited for 100 ms, then flag = 0 and reset."""
    host = silent()
    m = machine(standin_boot, 1, P, P, host=host)
    marks = []
    inner = host._on_line
    host._on_line = lambda usart, line: (marks.append(m.ticks), inner(usart, line))
    out = m.run(BIG)
    assert out.kind == 'RESET_REQUESTED' and host.lines == [b'get_down'] * 100
    # The stock pass is 105 ms of tick time plus a busy loop that it sizes for 100 ms.
    assert {b - a for a, b in zip(marks, marks[1:])} == {205}
    assert erased(m.boot_events()) == [2] and flag_writes(m.boot_events()) == [0]
    assert_loader_sectors_untouched(m)


def test_the_standin_starts_the_application_as_the_loader_does(standin_boot):
    """Section 4.3, as far as the stand-in reproduces it (sim/standin/README.md)."""
    m = machine(standin_boot, 0, P, P)
    out = m.run()
    h = out.handoff
    assert out.kind == 'APP_ENTERED' and out.pc == SYNTH_ENTRY
    assert h['vtor'] == 0x0800C200 and m.vtor_writes[-1] == 0x0800C200
    assert h['sp'] != struct.unpack_from('<I', P, 0x200)[0]
    assert m.reset_sp - 0x40 <= h['sp'] < m.reset_sp          # the bootloader's stack, not the image's
    assert 0x08000000 <= h['lr'] & ~1 < 0x08008000             # entered by a call, so it could return
    assert h['primask'] == 0 and not h['in_handler']
    assert h['systick_ctrl'] == 0x5 and m.reg[0xE000E014] == 0x3E7F
    assert h['irq_enables'] == [15, 57, 58, 70]
    assert h['rcc_apb2enr'] & (1 << 4) and h['rcc_apb1enr'] & (1 << 17)
    assert h['flash_locked'] and h['iwdg_keys'] == [] and not m.flash.events
    u1, u2 = m.usart[0x40011000], m.usart[0x40004400]
    assert u1.regs[0x08] == 0x1E6 and u2.regs[0x08] == 0xF3
    assert u1.regs[0x0C] & 0x2000 and u2.regs[0x0C] & 0x2000
    assert len(u1.tx) == 0


def test_the_standin_application_enters_the_bootloader_when_offered(standin_boot, standin_app):
    """The stand-in stock application under the stand-in bootloader: polls, takes the offer,
    writes the flag the way section 4.1 measured, resets; the bootloader then takes the image and starts it."""
    assert struct.unpack_from('<II', standin_app) == (image.crc(standin_app[8:]), len(standin_app))
    host = Host(poll_reply=b'down none\r')
    m = machine(standin_boot, 0, standin_app, standin_app, host=host, stop_at_app=False)
    assert m.run(3_000_000).kind == 'LIMIT' and host.polls >= 3 and not m.flash.events
    assert host.lines == [b'get_down'] * host.polls and m.reg[0xE000ED08] == 0x0800C200
    # The offer, to the application; then, after its reset, to the bootloader.
    first = m.host = Host(poll_reply=OFFER)
    out = m.run(BIG)
    assert out.kind == 'RESET_REQUESTED' and first.lines[-1].startswith(b'result ')
    assert [(e.kind, e.address, e.value) for e in m.boot_events()] == [
        ('erase', image.FLAG, 2), ('program', image.FLAG, 1)]
    second = m.host = Host(poll_reply=OFFER, image=S)
    m.reboot()
    outcomes = []
    while len(outcomes) < 4:
        outcomes.append(m.run(BIG).kind)
        if outcomes[-1] != 'RESET_REQUESTED':
            break
        m.reboot()
    # S is a synthetic image that ends in a branch to itself, which the machine reports as HANG.
    assert outcomes == ['RESET_REQUESTED', 'HANG'] and second.done
    assert which(m) == 'S' and flag(m) == 0
    assert_loader_sectors_untouched(m)
    assert_exact(m)


# ------------------------------------------------------------------ side by side with the stock one
def observe(boot, flag_value, primary, staging, host, cut=None, restart=False):
    """Everything the ESP32 and the flash can see of one scenario, without anything that
    differs by construction: code addresses, the wording of the result line, time between polls."""
    m = machine(boot, flag_value, primary, staging, host=host)
    sent = []                                   # (tick, byte) of everything the MCU sends on the link
    if host is not None:
        inner = host.on_tx

        def on_tx(machine_, usart, byte):
            if usart.name == 'USART1':
                sent.append((machine_.ticks, byte))
            inner(machine_, usart, byte)
        host.on_tx = on_tx
    if cut is not None:
        m.cut_after_flash_events = cut
    boots, verdict = follow(m, exact=False)
    if restart:                                 # a fresh session after the first one ended
        request_update(m)
        m.reboot()
        more, verdict = follow(m, exact=False)
        boots += more
    link = bytes(byte for _, byte in sent)
    # Each `result` line is 14 bytes and a carriage return; what follows the word is not compared.
    lines = link.count(b'result ')
    link, replaced = re.subn(rb'result [^\r]{7}\r', b'result <7 bytes>\r', link)
    assert replaced == lines
    cancel = [tick for tick, byte in sent if byte == 0x18]
    acks = [tick for tick, byte in sent if byte == 0x06]
    return {
        'verdict': verdict,
        'outcomes': [out.kind for out, _ in boots],
        'link': link,
        'flash operations': [[(e.kind, e.address, e.size, e.value) for e in events] for _, events in boots],
        'flash': hashlib.sha256(m.flash_bytes()[0x8000:]).hexdigest(),
        'inexact programs': m.flash.inexact,
        'silence before the cancel, ms': cancel[0] - acks[-1] if cancel and acks and cancel[0] > acks[-1] else None,
    }


SCENARIOS = {
    'flag zero, valid primary': lambda: (0, P, P, None, {}),
    'flag zero, different valid staging': lambda: (0, P, S, None, {}),
    'flag zero, corrupt primary, no staging': lambda: (0, corrupt(P), b'', None, {}),
    'flag zero, corrupt primary, same image in staging': lambda: (0, corrupt(P), P, None, {}),
    'window, silent host': lambda: (1, P, P, silent(), {}),
    'window, reply without an offer': lambda: (0xFF, P, P, Host(poll_reply=b'down none\r'), {}),
    'transfer': lambda: (1, P, P, Host(poll_reply=OFFER, image=S), {}),
    'transfer of 288 blocks': lambda: (1, P, P, Host(poll_reply=OFFER, image=app(0x22, 0x9000)), {}),
    'transfer in checksum mode': lambda: (1, P, P, Host(poll_reply=OFFER, image=S, force_checksum=True), {}),
    'transfer, corrupt block': lambda: (1, P, P, Host(poll_reply=OFFER, image=S, faults={5: 'corrupt'}), {}),
    'transfer, repeated block': lambda: (1, P, P, Host(poll_reply=OFFER, image=S, faults={5: 'duplicate'}), {}),
    'transfer, sender stalls': lambda: (1, P, P, Host(poll_reply=OFFER, image=S, faults={5: 'stall'}), {}),
    'transfer, sender cancels': lambda: (1, P, P, Host(poll_reply=OFFER, image=S, faults={5: 'cancel'}), {}),
    'transfer without the end of transmission': lambda: (1, P, P, Host(poll_reply=OFFER, image=S, send_eot=False), {}),
    'second transfer in one session, then a fresh session': lambda: (
        1, P, P, Host(poll_reply=OFFER, image=S, faults={5: 'cancel'}, then=Host(poll_reply=OFFER, image=T)),
        {'restart': True}),
    'power cut in the transfer': lambda: (1, P, P, Host(poll_reply=OFFER, image=S), {'cut': len(S) // 2}),
    'power cut in the copy': lambda: (0, P, S, None, {'cut': len(S) // 2}),
}


@pytest.mark.stock
@pytest.mark.parametrize('name', SCENARIOS)
def test_the_standin_behaves_like_the_stock_bootloader(boot, standin_boot, name):
    def run(loader):
        flag_value, primary, staging, host, extra = SCENARIOS[name]()
        if extra.get('restart'):
            host.then.then = None
        return observe(loader, flag_value, primary, staging, host, **extra)
    stock, ours = run(boot), run(standin_boot)
    # Our own synthetic images and protocol bytes only: a failure prints nothing of the stock image.
    silence = 'silence before the cancel, ms'
    if stock[silence] is not None:
        # 32 waits of 500 ms. The stock bootloader was measured at 16.53 s, about 17 ms more per
        # wait than the 500 ms it asks for; the stand-in waits exactly 500 ms.
        assert ours[silence] == 16000 and 16000 <= stock[silence] <= 16800
        stock[silence] = ours[silence]
    for key in stock:
        assert ours[key] == stock[key], 'the stand-in differs in: ' + key
