"""The stock bootloader's update mode: host polling, the XMODEM receiver, power cuts.

The host side (MIIO replies, XMODEM sender) is ``stockboot.host``, our own code.
"""
import collections

import pytest

from stockboot import image
from stockboot.host import ACK, CAN, CRC_REQ, NAK, Host
from stockboot.machine import Machine
from scenario import (BIG, OFFER, P, PRIMARY_SECTORS, S, STAGING_SECTORS, SYNTH_ENTRY, app, assert_loader_sectors_untouched,
                      erased, flag, flag_writes, follow, machine, programmed, silent, which)

pytestmark = pytest.mark.stock
STAGING = (image.SECONDARY, image.SECONDARY + 0x40000)


def staging_holds(m, img):
    off = image.SECONDARY - 0x08000000
    return m.flash_bytes()[off:off + len(img)] == img


def counts(host):
    return collections.Counter(host.rx_log)


# ------------------------------------------------------------------ the window
def test_window_is_100_polls_about_105_ms_of_waiting_plus_a_busy_loop_each(boot):
    host = silent()
    m = machine(boot, 1, P, P, host=host)
    marks = []
    inner = host._on_line
    host._on_line = lambda usart, line: (marks.append(m.ticks), inner(usart, line))
    out = m.run(BIG)
    assert out.kind == 'RESET_REQUESTED' and host.lines == [b'get_down'] * 100
    # HAL ticks (ms) between polls, not counting the busy loop (the model delivers one tick for it).
    assert {b - a for a, b in zip(marks, marks[1:])} == {105}
    # Each pass also spins the busy loop at 0x0800410C for 714286 iterations, called from 0x08003EF0;
    # the bootloader's own conversion at 0x08004116 makes that the count for a 100 ms request.
    loop = collections.Counter(n for lr, n in m.delays if lr == 0x08003EF4)
    assert loop[714286] == 99
    assert erased(m.boot_events()) == [2] and flag_writes(m.boot_events()) == [0]
    assert_loader_sectors_untouched(m)


@pytest.mark.parametrize('reply', [b'down none\r', b'ok\r', b'update_fw\r', b'down update_fx\r', b'error\r'])
def test_a_reply_without_an_offer_starts_no_transfer(boot, reply):
    host = Host(poll_reply=reply)
    m = machine(boot, 1, P, P, host=host)
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and host.polls == 100 and which(m) == 'P'
    assert all(not {6, 7} & set(erased(ev)) for _, ev in boots)


@pytest.mark.parametrize('reply', [OFFER, b'down update_fw', b'down  update_fw extra\r', b'zz update_fwq'])
def test_offer_needs_only_a_second_token_starting_with_the_keyword(boot, reply):
    host = Host(poll_reply=reply, image=S)
    m = machine(boot, 1, P, P, host=host)
    follow(m)
    # The bootloader answers with a 14-byte `result` line (text at 0x080050B4) before XMODEM starts.
    assert host.lines[0] == b'get_down' and host.lines[1].startswith(b'result ') and len(host.lines[1]) == 14
    assert host.done and which(m) == 'S'


# ------------------------------------------------------------------ the receiver
def test_a_transfer_in_crc_mode_is_staged_then_copied_on_the_next_boot(boot):
    host = Host(poll_reply=OFFER, image=S)
    m = machine(boot, 1, P, P, host=host)
    boots, verdict = follow(m)
    (first, ev1), (second, ev2) = boots
    assert host.crc_mode and counts(host) == {CRC_REQ: 1, ACK: len(S) // 128 + 1}
    # Start of transfer: flag sector and both staging sectors erased, flag left non-zero (0xFF).
    assert erased(ev1) == [2] + STAGING_SECTORS + [2] and flag_writes(ev1) == [0xFF, 0]
    assert programmed(ev1, *STAGING) == len(S) and programmed(ev1, image.PRIMARY, image.SECONDARY) == 0
    assert first.kind == 'RESET_REQUESTED'
    # Next boot: primary erased and rewritten from staging, then entered.
    assert erased(ev2) == PRIMARY_SECTORS and programmed(ev2, image.PRIMARY, image.SECONDARY) == len(S)
    assert second.kind == 'APP_ENTERED' and second.pc == SYNTH_ENTRY and which(m) == 'S' and flag(m) == 0


def test_update_replaces_an_erased_primary_when_flag_is_set(boot):
    host = Host(poll_reply=OFFER, image=S)
    m = machine(boot, 1, b'', b'', host=host)
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and which(m) == 'S'


def test_an_offer_without_the_flag_starts_no_update(boot):
    for primary, expect in ((P, 'APP_ENTERED'), (b'', 'RESET_LOOP')):
        host = Host(poll_reply=OFFER, image=S)
        m = machine(boot, 0, primary, b'', host=host)
        boots, verdict = follow(m)
        assert verdict == expect and host.polls == 0 and host.lines == []


def test_the_receiver_falls_back_to_checksums_after_32_crc_requests(boot):
    host = Host(poll_reply=OFFER, image=S, force_checksum=True)
    m = machine(boot, 1, P, P, host=host)
    follow(m)
    assert not host.crc_mode and counts(host) == {CRC_REQ: 32, NAK: 1, ACK: len(S) // 128 + 1}
    assert which(m) == 'S'


def test_sequence_number_wraps_past_255(boot):
    big = app(0x22, 0x9000)                              # 288 blocks of 128 bytes
    host = Host(poll_reply=OFFER, image=big)
    m = machine(boot, 1, P, P, host=host)
    boots, verdict = follow(m)
    assert host.sent_blocks == 288 and host.resent == 0 and host.done
    assert staging_holds(m, big) and verdict == 'APP_ENTERED'
    assert m.flash_bytes()[0xC000:0xC000 + len(big)] == big


@pytest.mark.parametrize('fault,naks,acks', [('corrupt', 1, 97), ('bad_complement', 1, 97), ('duplicate', 0, 98)])
def test_single_block_faults_are_recovered(boot, fault, naks, acks):
    host = Host(poll_reply=OFFER, image=S, faults={5: fault})
    m = machine(boot, 1, P, P, host=host)
    follow(m)
    c = counts(host)
    assert (c[NAK], c[ACK]) == (naks, acks) and host.done
    assert staging_holds(m, S) and which(m) == 'S'       # a repeated block is acknowledged, not rewritten


def test_out_of_sequence_block_is_refused_without_any_retry_limit(boot):
    host = Host(poll_reply=OFFER, image=S, faults={5: 'skip'})
    m = machine(boot, 1, P, P, host=host)
    out = m.run(40_000_000)
    c = counts(host)
    assert out.kind == 'LIMIT' and c[ACK] == 5 and c[NAK] > 40 and c[CAN] == 0
    assert programmed(m.boot_events(), *STAGING) == 5 * 128 and flag(m) == 0xFF
    assert_loader_sectors_untouched(m)


def test_a_stalled_sender_is_cancelled_after_32_timeouts_and_polled_again(boot):
    host = Host(poll_reply=OFFER, image=S, faults={5: 'stall'})
    m = machine(boot, 1, P, P, host=host)
    boots, verdict = follow(m)
    assert host.rx_log[:9] == [CRC_REQ] + [ACK] * 5 + [CAN] * 3
    assert bytes(host.rx_log[9:]) == b'get_down\r' * 99   # the pass counter is not restarted
    assert verdict == 'APP_ENTERED' and which(m) == 'P'   # staging incomplete, primary untouched
    assert flag_writes(boots[0][1]) == [0xFF, 0] and boots[1][1] == []


def test_two_can_bytes_abort_with_an_ack(boot):
    host = Host(poll_reply=OFFER, image=S, faults={5: 'cancel'})
    m = machine(boot, 1, P, P, host=host)
    boots, verdict = follow(m)
    assert host.rx_log[:7] == [CRC_REQ] + [ACK] * 6 and verdict == 'APP_ENTERED' and which(m) == 'P'


def test_eot_is_not_what_installs_an_image(boot):
    # All blocks but no EOT: the receiver times out and cancels, yet staging is complete and
    # CRC-valid, so the next boot installs it anyway.
    host = Host(poll_reply=OFFER, image=S, send_eot=False)
    m = machine(boot, 1, P, P, host=host)
    boots, verdict = follow(m)
    assert not host.done and counts(host)[CAN] == 3 and verdict == 'APP_ENTERED' and which(m) == 'S'


def test_empty_transfer_still_erases_staging(boot):
    host = Host(poll_reply=OFFER, image=b'')
    m = machine(boot, 1, P, P, host=host)
    boots, verdict = follow(m)
    assert erased(boots[0][1]) == [2] + STAGING_SECTORS + [2]
    assert verdict == 'APP_ENTERED' and which(m) == 'P' and which(m, image.SECONDARY) == '-'


def test_second_transfer_in_the_same_session_lands_at_the_wrong_offset(boot):
    # SURPRISE: the staging write offset is not reset when a transfer is aborted. A retry in the
    # same bootloader session is written after the aborted bytes and can never validate.
    from scenario import T as retry_image
    retry = Host(poll_reply=OFFER, image=retry_image)
    host = Host(poll_reply=OFFER, image=S, faults={5: 'cancel'}, then=retry)
    m = machine(boot, 1, P, P, host=host)
    out = m.run(BIG)
    assert retry.done and out.kind == 'RESET_REQUESTED'
    writes = [e.address for e in m.boot_events() if e.kind == 'program' and e.address >= image.SECONDARY]
    second = writes[5 * 128:]
    assert min(second) == image.SECONDARY + 5 * 128 and len(second) == len(retry_image)
    assert not staging_holds(m, retry_image)
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and which(m) == 'P'
    # A retry in a fresh session works: the flag is set again the way the stock app sets it.
    from scenario import request_update
    request_update(m)
    m.host = Host(poll_reply=OFFER, image=retry_image)
    m.reboot()
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and which(m) == 'T'


def test_1k_blocks_silence_the_receiver(boot):
    # HAZARD: an STX (1024-byte) packet is accepted by the header switch but the receiver then
    # stops responding: no ACK/NAK/CAN, no flash activity, no poll, for the whole run.
    host = Host(poll_reply=OFFER, image=S, block=1024)
    m = machine(boot, 1, P, P, host=host)
    out = m.run(60_000_000)
    assert out.kind == 'LIMIT' and host.rx_log == [CRC_REQ] and m.ticks > 30_000
    assert programmed(m.boot_events(), *STAGING) == 0 and flag(m) == 0xFF
    assert_loader_sectors_untouched(m)
    # A power cycle recovers: the flag is still non-zero, so the window opens again.
    m.host = silent()
    m.reboot()
    boots, verdict = follow(m)
    assert m.host.polls == 100 and verdict == 'APP_ENTERED' and which(m) == 'P'


def test_repeating_an_acknowledged_block_is_cancelled_on_the_25th_repeat(boot):
    # The receiver's error budget (25, set at 0x080043C6) is spent by repeats of the previous block:
    # 24 repeats are acknowledged, the 25th is answered with a cancel.
    host = Host(poll_reply=OFFER, image=S, faults={5: 'repeat'})
    m = machine(boot, 1, P, P, host=host)
    out = m.run(60_000_000)
    c = counts(host)
    assert host.state == 'cancelled' and c[ACK] == 5 + 1 + 24 and c[CAN] >= 1 and host.repeats == 1 + 25
    assert programmed(m.boot_events(), *STAGING) == 6 * 128
    assert_loader_sectors_untouched(m)


def test_timing_scale_does_not_change_what_a_transfer_does_to_flash(boot):
    def trace(scale):
        m = machine(boot, 1, P, P, host=Host(poll_reply=OFFER, image=S), tick_scale=scale)
        out = m.run(BIG)
        return out.kind, [(e.kind, e.address, e.value) for e in m.boot_events()]
    assert trace(1) == trace(50)


# ------------------------------------------------------------------ an app that returns
def test_app_that_returns_reaches_the_update_loop_but_stalls_at_the_first_poll(boot):
    # Flag is zero. The hand-off is a call (0x08003E04); when the application's entry returns,
    # main falls through to the update loop (0x080040EC -> 0x080040F2 -> 0x08003E84).
    # But the hand-off switched the SysTick interrupt off, so the HAL tick is frozen and the
    # first 100 ms reply wait never expires: one poll, then nothing.
    returning = image.synthetic_app(0x0800C200, 0x55, 0x2000, returns=True)
    host = Host(poll_reply=OFFER, image=S)
    m = machine(boot, 0, returning, returning, host=host, stop_at_app=False)
    out = m.run(30_000_000)
    assert out.kind == 'LIMIT' and m.app_blocks == 1 and host.polls == 1 and len(host.lines) == 1
    assert m.flash.events == [] and m.reg[0xE000E010] & 2 == 0
    assert_loader_sectors_untouched(m)


def test_app_that_restores_vtor_and_tick_then_returns_gets_a_working_window_with_flag_zero(boot):
    # Same, but the application first points VTOR back at the bootloader and re-enables the
    # SysTick interrupt. The bootloader then runs its normal window and can install an image,
    # with the flag never having been written by the application.
    returning = image.synthetic_app(0x0800C200, 0x55, 0x2000, returns='restore')
    host = Host(poll_reply=OFFER, image=S)
    m = machine(boot, 0, returning, returning, host=host, stop_at_app=False)
    out = m.run(BIG)
    assert out.kind == 'RESET_REQUESTED' and host.done and staging_holds(m, S)
    assert erased(m.boot_events()) == [2] + STAGING_SECTORS + [2] and flag(m) == 0
    m.stop_at_app = True
    m.reboot()
    boots, verdict = follow(m)
    assert verdict == 'APP_ENTERED' and which(m) == 'S'
    # With no offer the window runs its 100 polls, clears the flag and resets as usual.
    host = silent()
    m = machine(boot, 0, returning, returning, host=host, stop_at_app=False)
    out = m.run(BIG)
    assert out.kind == 'RESET_REQUESTED' and host.polls == 100 and flag_writes(m.boot_events()) == [0]
    assert_loader_sectors_untouched(m)


# ------------------------------------------------------------------ power cuts
def _events_in(boot, flag_value, primary, secondary, host):
    m = machine(boot, flag_value, primary, secondary, host=host)
    m.run(BIG)
    return len(m.boot_events())


def _cut_points(total):
    edge = [1, 2, 3, 4, 5, total - 3, total - 2, total - 1, total]
    spread = [total * k // 7 for k in range(1, 7)]
    return sorted({n for n in edge + spread if 1 <= n <= total})


def test_power_cut_anywhere_in_a_transfer_keeps_a_bootable_image(boot):
    total = _events_in(boot, 1, P, P, Host(poll_reply=OFFER, image=S))
    assert total == len(S) + 6                           # 4 erases + 2 flag writes + data bytes
    for cut in _cut_points(total):
        m = machine(boot, 1, P, P, host=Host(poll_reply=OFFER, image=S))
        m.cut_after_flash_events = cut
        assert m.run(BIG).kind == 'POWER_CUT'
        m.cut_after_flash_events = None
        m.host = silent()                                # the host is gone after the cut
        m.reboot()
        boots, verdict = follow(m)
        assert verdict == 'APP_ENTERED', 'cut %d' % cut
        # Old image unless every data byte had already been staged.
        assert which(m) == ('S' if cut >= total - 2 else 'P'), 'cut %d' % cut
        if cut < total:
            assert m.host.polls == 100, 'cut %d: flag was non-zero, window reopens' % cut


def test_power_cut_anywhere_in_the_copy_ends_with_the_new_image(boot):
    total = _events_in(boot, 0, P, S, None)
    assert total == len(S) + 3
    for cut in _cut_points(total):
        m = machine(boot, 0, P, S)
        m.cut_after_flash_events = cut
        assert m.run(BIG).kind == 'POWER_CUT'
        m.cut_after_flash_events = None
        m.reboot()
        boots, verdict = follow(m)
        assert verdict == 'APP_ENTERED' and which(m) == 'S', 'cut %d' % cut
        assert len(boots) <= 2, 'cut %d' % cut


def test_power_cut_while_erasing_a_bad_primary_still_heals_from_staging(boot):
    from scenario import corrupt
    for cut in (1, 2, 3):
        m = machine(boot, 0, corrupt(P), P)
        m.cut_after_flash_events = cut
        assert m.run(BIG).kind == 'POWER_CUT'
        m.cut_after_flash_events = None
        m.reboot()
        boots, verdict = follow(m)
        assert verdict == 'APP_ENTERED' and which(m) == 'P', 'cut %d' % cut


# ------------------------------------------------------------------ how the stock app asks for an update
def test_stock_app_update_entry_erases_sector_2_and_writes_flag_1(stock_flash):
    # The routine at 0x080199F6 of the original 3H application, version 17 (the only code in the app that refers to 0x08008000).
    # Run just that routine on the full stock image until its second flash operation.
    m = Machine(stock_flash)
    m.stop_at_app = False
    m._pc = 0x080199F6 | 1
    m.cut_after_flash_events = 2
    out = m.run(50_000_000)
    assert out.kind == 'POWER_CUT'
    assert [(e.kind, e.address, e.size, e.value) for e in m.flash.events] == [
        ('erase', 0x08008000, 0x4000, 2), ('program', image.FLAG, 1, 1)]
    assert_loader_sectors_untouched(m)
