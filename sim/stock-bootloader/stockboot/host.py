"""The other end of the update UART: a scripted MIIO module plus an XMODEM sender.

Our own implementation of the public protocols (the MIIO serial command keywords and
XMODEM/XMODEM-CRC). The script is deliberately dumb and configurable so tests can inject
every fault we care about.
"""
from __future__ import annotations

from dataclasses import dataclass, field

SOH, STX, EOT, ACK, NAK, CAN, CRC_REQ = 0x01, 0x02, 0x04, 0x06, 0x15, 0x18, 0x43
LINK_UART = 'USART1'


def crc16_xmodem(data: bytes) -> int:
    crc = 0
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021 if crc & 0x8000 else crc << 1) & 0xFFFF
    return crc


def frame(seq: int, payload: bytes, crc_mode: bool, header: int | None = None) -> bytes:
    head = header if header is not None else (SOH if len(payload) == 128 else STX)
    out = bytes((head, seq & 0xFF, ~seq & 0xFF)) + payload
    if crc_mode:
        return out + crc16_xmodem(payload).to_bytes(2, 'big')
    return out + bytes((sum(payload) & 0xFF,))


@dataclass
class Host:
    """``poll_reply`` answers the bootloader's poll line; ``image`` is what XMODEM sends.

    ``faults`` maps a 0-based block index to one of: 'corrupt' (bad check value once),
    'bad_complement' (once), 'duplicate' (send the block twice), 'skip' (leave it out),
    'stall' (stop talking for good), 'cancel' (send CAN CAN instead), 'repeat' (send the
    block again after every ACK, for ever).
    """
    poll_reply: bytes | None = b'down none\r'
    image: bytes = b''
    block: int = 128
    force_checksum: bool = False
    pad: int = 0x1A
    faults: dict = field(default_factory=dict)
    send_eot: bool = True
    max_polls_answered: int | None = None
    then: 'Host | None' = None      # takes over once this script has gone silent or was cancelled

    def __post_init__(self):
        self.line = bytearray()
        self.lines: list[bytes] = []
        self.state = 'idle'
        self.index = 0
        self.crc_mode = True
        self.rx_log: list[int] = []       # control bytes seen from the receiver while in XMODEM
        self.sent_blocks = 0
        self.resent = 0
        self.done = False
        self.polls = 0
        self._fault_done: set = set()
        self._dup_pending = False
        self.repeats = 0

    # -- called by Machine for every byte the MCU transmits
    def on_tx(self, machine, usart, byte):
        if usart.name != LINK_UART:
            return
        if self.then is not None and self.state in ('silent', 'cancelled'):
            self.then.on_tx(machine, usart, byte)
            return
        if self.state == 'idle':
            if byte == 0x0D:
                line = bytes(self.line)
                self.line.clear()
                self.lines.append(line)
                self._on_line(usart, line)
            else:
                self.line.append(byte)
            return
        self.rx_log.append(byte)
        self._xmodem(usart, byte)

    def _on_line(self, usart, line):
        if line == b'get_down':
            self.polls += 1
            if self.poll_reply is not None and (self.max_polls_answered is None or self.polls <= self.max_polls_answered):
                usart.rx.extend(self.poll_reply)
        elif line.startswith(b'result') and self.poll_reply and b'update_fw' in self.poll_reply:
            self.state = 'wait_start'

    def _blocks(self):
        return (len(self.image) + self.block - 1) // self.block

    def _send_block(self, usart):
        if self.index >= self._blocks():
            if self.send_eot:
                usart.rx.append(EOT)
                self.state = 'eot'
            else:
                self.state = 'silent'
            return
        fault = self.faults.get(self.index) if self.index not in self._fault_done else None
        if fault == 'stall':
            self.state = 'silent'
            return
        if fault == 'cancel':
            usart.rx.extend((CAN, CAN))
            self.state = 'silent'
            return
        if fault == 'skip':
            self._fault_done.add(self.index)
            self.index += 1
            return self._send_block(usart)
        chunk = self.image[self.index * self.block:(self.index + 1) * self.block]
        chunk = chunk + bytes([self.pad]) * (self.block - len(chunk))
        data = bytearray(frame(self.index + 1, chunk, self.crc_mode))
        if fault == 'corrupt':
            data[-1] ^= 0x55
            self._fault_done.add(self.index)
        elif fault == 'bad_complement':
            data[2] ^= 0x01
            self._fault_done.add(self.index)
        elif fault == 'repeat':
            self._dup_pending = True         # never cleared for this block: resend after every ACK
            self.repeats += 1
        elif fault == 'duplicate':
            self._dup_pending = True
            self._fault_done.add(self.index)
        usart.rx.extend(data)
        self.sent_blocks += 1

    def _xmodem(self, usart, byte):
        if self.state == 'wait_start':
            if byte == CRC_REQ and self.force_checksum:
                return                      # ignore until the receiver falls back to NAK
            if byte in (CRC_REQ, NAK):
                self.crc_mode = byte == CRC_REQ
                self.state = 'data'
                self._send_block(usart)
        elif self.state == 'data':
            if byte == ACK:
                if self._dup_pending:
                    self._dup_pending = False
                else:
                    self.index += 1
                self._send_block(usart)
            elif byte == NAK:
                self.resent += 1
                self._send_block(usart)
            elif byte == CAN:
                self.state = 'cancelled'
        elif self.state == 'eot':
            if byte == ACK:
                self.done = True
                self.state = 'idle'
            elif byte == NAK:
                usart.rx.append(EOT)
