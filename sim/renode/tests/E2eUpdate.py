"""Robot library of e2e_update.robot: joins the simulated MCU to the ESP32's update code.

The MCU is the Renode machine; its USART1 is connected to a Renode socket terminal. The ESP32's
side is the process built by sim/e2e/build-host.sh from the firmware's own sources. This library
is the wire between them and the clock for both: it lets the machine run for one step of
virtual time, gives the bytes the UART produced to the process together with that time, and
writes the process's answer to the UART. See docs/rust-rewrite/END_TO_END_SIMULATION.md.
"""
import re
import select
import socket
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from robot.api import logger
from robot.libraries.BuiltIn import BuiltIn

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'stock-bootloader'))
from stockboot import image, standin  # noqa: E402  (our own packer and flash builder; no emulator)

# One step of virtual time. Every step is a round trip to Renode and one to the process, so their
# number is part of what a run costs. While blocks flow, a short step: the receiver answers within
# a tick or two. Otherwise a long one, still well inside the 100 ms a poll waits for its reply.
QUANTUM_MS = 20
TRANSFER_QUANTUM_MS = 2
RAM, RAM_BYTES = 0x20000000, 0x40000
# stm32_update_link_phase_t and stm32_update_phase_t, as the process prints them.
LINK_PHASE = ('idle', 'handover', 'transfer', 'ended', 'refused')
# miot_ext_state_t: the probe of service 91 (docs/MIIO_EXTENSIONS.md section 2).
EXT_STATE = ('unknown', 'probing', 'armed', 'absent')
# stm32_update_boot_t: what the ESP32 concludes about the MCU after a transfer.
BOOT = ('not-run', 'waiting', 'not-seen', 'observed', 'confirmed', 'mismatch')
# Fields the process prints as text: 91:4 (`<len>,<crc>`, `-` first while unread) and 91:5.
TEXT_FIELDS = ('image', 'version')
SENDER_PHASE = ('wait-poll', 'offered', 'blocks', 'ending', 'sent', 'stopped')
SENDER_ERROR = ('ok', 'no-poll', 'not-accepted', 'cancelled', 'no-reply', 'source', 'not-confirmed', 'timeout')


class E2eUpdate:
    ROBOT_LIBRARY_SCOPE = 'TEST'

    def __init__(self):
        self.host = None
        self.link = None
        self.remote = None
        self.flowing = False
        # Where the host's time goes: [calls, seconds] per kind of work, printed at the end of a test.
        self.cost = {'run': [0, 0.0], 'monitor': [0, 0.0], 'wire': [0, 0.0], 'esp32': [0, 0.0]}
        self.now_ms = 0
        self.sent = bytearray()        # everything the MCU has sent since the last mark
        self.status = {}
        self.images = {}
        self.scratch = tempfile.TemporaryDirectory(prefix='e2e-update-')

    # ------------------------------------------------------------------ set-up
    def _renode(self, command, quiet=False):
        """One monitor command. `quiet` sends it to Renode's keyword server directly instead of
        through Robot, which keeps it out of the log: the clock alone is tens of thousands of
        commands per test, and a slot read-back is megabytes of text."""
        if not quiet:
            return BuiltIn().run_keyword('Execute Command', command)
        if self.remote is None:
            self.remote = BuiltIn().get_library_instance('Remote')
        started = time.perf_counter()
        try:
            return self.remote.run_keyword('ExecuteCommand', [command], None)
        finally:
            self._spent('run' if command.startswith('emulation RunFor') else 'monitor', started)

    def _spent(self, kind, started):
        self.cost[kind][0] += 1
        self.cost[kind][1] += time.perf_counter() - started

    def monitor_path(self, path):
        """Escape spaces only for Renode monitor arguments, leaving OS paths intact."""
        return str(path).replace(' ', r'\ ')

    def prepare_images(self, standin_dir, app_slot_image):
        """Reads the stand-in bootloader and stock application (ELF files of sim/standin) and this
        project's packed MCU firmware. Returns the path of the stock stand-in's slot image."""
        directory = Path(standin_dir)
        self.images = {
            'boot': standin.bootloader((directory / standin.BOOT_NAME).read_bytes()),
            'stock': standin.slot((directory / standin.APP_NAME).read_bytes()),
            'app': Path(app_slot_image).read_bytes(),
        }
        for name in ('stock', 'app'):
            crc, length = struct.unpack_from('<II', self.images[name])
            assert length == len(self.images[name]) and crc == image.crc(self.images[name][8:]), name
        assert self.images['app'] != self.images['stock']
        path = Path(self.scratch.name) / 'stock-standin.slot.bin'
        path.write_bytes(self.images['stock'])
        return str(path)

    def load_mcu_flash(self, primary, flag=0):
        """The whole flash as a unit holds it: bootloader, mode flag, `primary` in the primary
        slot, an erased staging slot. The first 32 KiB are mirrored at address 0 (see the platform)."""
        flash = Path(self.scratch.name) / 'flash.bin'
        flash.write_bytes(image.build_flash(self.images['boot'], int(flag), self.images[primary], b''))
        boot = Path(self.scratch.name) / 'boot.bin'
        boot.write_bytes(self.images['boot'])
        self._renode('sysbus LoadBinary @%s 0x08000000' % self.monitor_path(flash), quiet=True)
        self._renode('sysbus LoadBinary @%s 0x00000000' % self.monitor_path(boot), quiet=True)

    def connect_mcu_uart(self):
        """USART1 on a Renode socket terminal, and this library on the other end of it."""
        probe = socket.socket()
        probe.bind(('127.0.0.1', 0))
        port = probe.getsockname()[1]
        probe.close()
        self._renode('emulation CreateServerSocketTerminal %d "mculink" false' % port)
        self._renode('connector Connect sysbus.usart1 mculink')
        for attempt in range(50):
            try:
                self.link = socket.create_connection(('127.0.0.1', port), timeout=2)
                break
            except OSError:
                time.sleep(0.1)
        else:
            raise AssertionError('no connection to the UART terminal')
        self.link.setblocking(False)

    def start_esp32_side(self, executable, app_slot_image, stock_slot_image, app_key):
        """`app_key`: the public key the image is signed with, as the ESP32's firmware has it."""
        self.host = subprocess.Popen([executable, app_slot_image, stock_slot_image, app_key], stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, text=True, bufsize=1)

    def stop_esp32_side(self):
        logger.console('\n      %.0f s of virtual time; host time: %s' % (self.now_ms / 1000, ', '.join(
            '%s %d calls %.1f s' % (kind, calls, seconds) for kind, (calls, seconds) in self.cost.items())))
        if self.link is not None:
            self.link.close()
            self.link = None
        if self.host is not None:
            try:
                self.host.stdin.write('quit\n')
                self.host.stdin.close()
                code = self.host.wait(timeout=10)
            except (OSError, subprocess.TimeoutExpired):
                self.host.kill()
                code = self.host.wait()
            self.host = None
            assert code == 0, 'the ESP32-side process ended with %d' % code
        self.scratch.cleanup()

    # ------------------------------------------------------------------ the wire and the clock
    def _ask(self, line):
        self.host.stdin.write(line + '\n')
        self.host.stdin.flush()
        answer = self.host.stdout.readline()
        assert answer, 'the ESP32-side process ended'
        return answer.strip()

    def _from_mcu(self):
        data = bytearray()
        # Bytes of this quantum may still be on their way through the socket.
        while select.select([self.link], [], [], 0.002 if not data else 0)[0]:
            chunk = self.link.recv(65536)
            assert chunk, 'Renode closed the UART terminal'
            data += chunk
        return bytes(data)

    def _quantum(self, ms=None):
        if ms is None:
            ms = TRANSFER_QUANTUM_MS if self.flowing else QUANTUM_MS
        self._renode('emulation RunFor "%.6f"' % (ms / 1000), quiet=True)
        self.now_ms += ms
        started = time.perf_counter()
        received = self._from_mcu()
        self._spent('wire', started)
        self.sent += received
        started = time.perf_counter()
        fields = self._ask('step %d %s' % (int(self.now_ms), received.hex() or '-')).split()
        self._spent('esp32', started)
        if fields[0] != '-':
            self.link.sendall(bytes.fromhex(fields[0]))
        # Blocks are flowing when the sender has just answered the receiver.
        self.flowing = bool(received) and fields[0] != '-' and 'sender=2' in fields
        self.status = {}
        for field in fields[1:]:
            key, value = field.split('=', 1)
            self.status[key] = value if key in TEXT_FIELDS else int(value)

    def _namespace(self):
        s = self.status
        return dict(
            s, link=LINK_PHASE[s['phase']], sender=SENDER_PHASE[s['sender']], error=SENDER_ERROR[s['error']],
            probe=EXT_STATE[s['ext']], verdict=BOOT[s['boot']],
            image_read=not s['image'].startswith('-'),
            sent=bytes(self.sent), polls=bytes(self.sent).count(b'get_down\r'), now=self.now_ms,
            word=self.mcu_word, byte=self.mcu_byte, slot=self.slot_holds, trapped=self.trapped)

    def run_ms(self, ms, quantum_ms=None):
        quantum = None if quantum_ms is None else float(quantum_ms)
        end = self.now_ms + float(ms)
        while self.now_ms < end:
            self._quantum(quantum)

    def run_until(self, condition, limit_ms, quantum_ms=None):
        """Runs until the Python expression `condition` holds. It sees the process's status
        (ext, gen, caps, started, percent, image, version, boot, and by name: link, sender, error,
        probe, verdict, image_read), `sent` (what the
        MCU has sent since the last mark), `polls`, and the functions word(), byte(), slot(), trapped()."""
        quantum = None if quantum_ms is None else float(quantum_ms)
        end = self.now_ms + float(limit_ms)
        while self.now_ms < end:
            self._quantum(quantum)
            if eval(condition, {}, self._namespace()):
                logger.info('%s after %.1f s' % (condition, self.now_ms / 1000))
                return
        state = {k: v for k, v in self._namespace().items() if isinstance(v, (int, str))}
        raise AssertionError('not reached within %s ms: %s; state %s; the MCU last sent %r'
                             % (limit_ms, condition, state, bytes(self.sent[-64:])))

    def state_should_be(self, condition):
        if not eval(condition, {}, self._namespace()):
            state = {k: v for k, v in self._namespace().items() if isinstance(v, (int, str))}
            raise AssertionError('%s does not hold; state %s; the MCU last sent %r'
                                 % (condition, state, bytes(self.sent[-160:])))

    def mark(self):
        """Forgets what the MCU has sent so far."""
        self.sent.clear()

    # ------------------------------------------------------------------ the ESP32's side
    def request_install(self, what):
        """What `mcu.install` does once the job has the image verified: ask for the UART."""
        answer = self._ask('install %s %d' % (what, int(self.now_ms)))
        assert answer == 'ok', 'the update was not started: ' + answer

    def esp32_restarts(self):
        """Power cut or restart of the ESP32: its RAM is gone, its image store is not."""
        assert self._ask('restart %d' % int(self.now_ms)) == 'ok'

    def esp32_trusts_another_key(self):
        """The ESP32 restarts with a firmware built with another MCU signing key: the image in its
        store is no longer signed by a key it trusts."""
        assert self._ask('rekey %d' % int(self.now_ms)) == 'ok'

    def install_should_be_refused(self, what):
        """`mcu.install` finds nothing to offer: the UART is never asked for."""
        answer = self._ask('install %s %d' % (what, int(self.now_ms)))
        assert answer == 'refused', 'the update was started: ' + answer

    # ------------------------------------------------------------------ the MCU
    def mcu_word(self, address):
        return int(self._renode('sysbus ReadDoubleWord 0x%08X' % address, quiet=True).strip(), 0)

    def mcu_byte(self, address):
        return int(self._renode('sysbus ReadByte 0x%08X' % address, quiet=True).strip(), 0)

    def trapped(self):
        """How often models/WriteTrap.cs has stopped the processor."""
        return int(self._renode('sysbus.trap Hits', quiet=True).strip(), 0)

    def mcu_loses_power(self):
        """Power is cut and returns: flash keeps what it holds, RAM and every peripheral start
        over, and the processor starts at the reset vector."""
        self._renode('machine Reset')
        self._renode('sysbus ZeroRange 0x%08X 0x%X' % (RAM, RAM_BYTES))
        self._renode('sysbus.cpu Reset')
        self._renode('sysbus.cpu IsHalted false')
        logger.info('MCU power cut at %.3f s' % (self.now_ms / 1000))

    def _flash(self, address, size):
        data = bytearray()
        while len(data) < size:
            part = min(0x4000, size - len(data))
            text = self._renode('sysbus ReadBytes 0x%08X %d' % (address + len(data), part), quiet=True)
            chunk = bytes(int(value, 16) for value in re.findall(r'0x([0-9A-Fa-f]{2})\b', text))
            assert len(chunk) == part, 'short read of the flash'
            data += chunk
        return bytes(data)

    def _expected(self, slot, name):
        """What a slot holds when it holds the image: the image, then erased flash. In the staging
        slot the last 128-byte block of the transfer is filled up with 0x1A first, as sent."""
        base, room = {'primary': (image.PRIMARY, 0x34000), 'staging': (image.SECONDARY, 0x40000)}[slot]
        content = self.images[name]
        if slot == 'staging':
            content += b'\x1a' * (-len(content) % 128)
        return base, content + b'\xff' * (room - len(content))

    def slot_holds(self, slot, name):
        base, expected = self._expected(slot, name)
        return self._flash(base, len(expected)) == expected

    def slot_should_hold(self, slot, name):
        base, expected = self._expected(slot, name)
        actual = self._flash(base, len(expected))
        differing = [offset for offset in range(len(expected)) if actual[offset] != expected[offset]]
        assert not differing, 'the %s slot does not hold the %s image: %d bytes differ, from offset 0x%X to 0x%X' % (
            slot, name, len(differing), differing[0], differing[-1])

    def slot_should_be_erased(self, slot):
        base, expected = self._expected(slot, 'stock')
        assert self._flash(base, len(expected)) == b'\xff' * len(expected), 'the %s slot is not erased' % slot

    def bootloader_sectors_should_be_untouched(self):
        """S9: nothing writes sectors 0-1; in sector 2 only the flag byte is ever programmed."""
        assert self._flash(image.FLASH_BASE, 0x8000) == self.images['boot'], 'sectors 0-1 changed'
        assert self._flash(image.FLAG + 1, 0x3FFF) == b'\xff' * 0x3FFF, 'sector 2 holds more than the flag'
