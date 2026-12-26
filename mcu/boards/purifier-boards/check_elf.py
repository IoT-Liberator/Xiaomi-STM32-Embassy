"""Run linked release ELF startup and isolated register checks in Unicorn.

From mcu, first build each product with xtask. Run
    python3 boards/purifier-boards/check_elf.py mb3 meb1 mb5 vb4 za1
with Unicorn 2.1, pyelftools and the Rust llvm-tools component. Only application ELFs
are needed. The probe executes startup through board initialization, then
calls the linked drive function and IRQ handlers synchronously. It assumes
the Rust release ABI of this workspace. No scheduler, oscillator timing,
actual GPIO electronics or motor dynamics are simulated here.
"""

import argparse
import hashlib
import shutil
import struct
import subprocess
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

from elftools.elf.elffile import ELFFile
from unicorn import (
    UC_ARCH_ARM,
    UC_HOOK_MEM_READ,
    UC_HOOK_MEM_WRITE,
    UC_MODE_MCLASS,
    UC_MODE_THUMB,
    Uc,
    UcError,
)
from unicorn.arm_const import (
    UC_ARM_REG_LR,
    UC_ARM_REG_PC,
    UC_ARM_REG_R0,
    UC_ARM_REG_R1,
    UC_ARM_REG_SP,
    UC_CPU_ARM_CORTEX_M4,
)

# Expected pin mux and electrical mode, independent of the runtime bindings.
# GPIO V1 keys encode the complete four-bit CNF:MODE field. GPIO V2 keys
# encode mode or AF, pull, speed and output type, in that order.
F4_PINS = {
    "mb3": {
        ("in", 0, 0, 0): "PA0 PB4 PC7 PC12",
        ("out", 0, 0, 0): "PA15 PB8 PB9 PB12 PB14 PC6 PC10",
        (2, 0, 3, 0): "PA1",
        (2, 0, 0, 0): "PB0",
        (3, 0, 0, 0): "PC8",
        (4, 1, 1, 1): "PA8 PB6 PB7 PC9",
        (5, 2, 3, 0): "PB13",
        (5, 0, 3, 0): "PB15",
        (7, 0, 1, 0): "PA9",
        (7, 0, 0, 0): "PA10",
        (8, 0, 1, 0): "PA11",
        (8, 0, 0, 0): "PA12",
        (9, 0, 0, 0): "PA6 PA7",
    },
    "meb1": {
        ("in", 1, 0, 0): "PA5",
        ("in", 0, 0, 0): "PA10 PB4",
        ("out", 0, 0, 0): "PA0 PA1 PB1 PB3 PB14 PC0 PC6 PC10 PC11 PC12 PC13 PD2",
        ("out", 1, 0, 0): "PB12 PC14",
        (1, 0, 0, 0): "PA9 PA15 PB10",
        (2, 0, 0, 0): "PB5",
        (3, 0, 0, 0): "PC7 PC8",
        (4, 1, 0, 1): "PA8 PB8 PB9 PC9",
        (5, 0, 0, 0): "PB13 PB15",
        (7, 0, 3, 0): "PA2 PA3 PB6 PB7",
        (8, 0, 3, 0): "PA11 PA12",
        (9, 0, 0, 0): "PA7",
    },
}
F1_PINS = {
    "mb5": {
        2: "PA5 PA11 PA15 PB8 PB12 PB14 PC3 PC6 PC7 PC13",
        4: "PA0 PA3 PA10 PC11",
        8: "PB4 PB10 PB11 PC12 PD2",
        10: "PA1 PA2 PA6 PA7 PA9 PB0 PB13 PB15 PC8 PC10",
        14: "PB6 PB7",
    },
    "vb4": {
        2: "PA1 PA15 PB2 PB4 PB5 PB12 PB14 PC6 PC7 PC8 PC13",
        4: "PA3 PB9 PC11 PD2",
        8: "PA5 PB0 PB6 PB7 PC4",
        10: "PA2 PA9 PA10 PA11 PB8 PB13 PB15 PC9 PC10 PC12",
        14: "PB10 PB11",
    },
    "za1": {
        2: "PA15 PB8 PB12 PB14 PC2 PC6 PC12",
        4: "PA0 PA3 PA10 PB4 PC7 PC11 PC15",
        10: "PA1 PA2 PA6 PA7 PB0 PB1 PB13 PB15 PC8",
        11: "PA9 PC10",
        14: "PB6 PB7 PB10 PB11",
    },
}
F4_U1, F4_U6 = 0x40011000, 0x40011400
U1, U2, U4 = 0x40013800, 0x40004400, 0x40004C00
T2, T3, T4, T5 = 0x40000000, 0x40000400, 0x40000800, 0x40000C00
I1, I2, I3 = 0x40005400, 0x40005800, 0x40005C00
VTOR = 0xE000ED08
# Initial high latches include input pull-ups on F1 and idle CS on all boards.
HIGH = {
    "mb3": "PA15 PB8 PB9 PB12 PC10",
    "meb1": "PB1 PB12 PC0 PC10 PC13 PC14",
    "mb5": "PA5 PA11 PB4 PB10 PB11 PB12 PC3 PC7 PC12 PD2",
    "vb4": "PA5 PA15 PB0 PB4 PB5 PB6 PB7 PB12 PC4 PC8",
    "za1": "PB12 PC2 PC12",
}
EXTICR = {
    "mb3": (0, 0x2001, 0),
    "meb1": (0, 0x0001, 0),
    "mb5": (0x0300, 0x0001, 0x0100),
    "vb4": (0, 0x1002, 0x0010),
    "za1": (0, 0x2001, 0),
}

INIT = "purifier_boards::init::init"
DRIVE = "<purifier_boards::resources::motor::Motor>::drive"
FEED = "<purifier_boards::resources::motor::Motor>::feed"
EVENTS = "purifier_boards::drivers::contacts::EVENTS"


@dataclass(frozen=True)
class Fan:
    timer: int
    channel: int
    psc: int
    trigger: int
    ticks: Callable[[int], int]
    active_low: bool = False
    rising_feedback: bool = False
    # Some timers subtract a count from half the period.
    compare_offset: int = 0


def rounded_ticks(rpm):
    # TIM5 accepts the full 32-bit period, rounded to the nearest tick.
    hz = rpm // 4
    return (56_000_000 + hz // 2) // hz


def direct_ticks(rpm):
    return 4_000_000 // rpm


def truncated_ticks(rpm):
    return 1_000_000 // (rpm // 4)


def slow_ticks(rpm):
    return 125_000 // (rpm // 4)


@dataclass(frozen=True)
class Product:
    pin_count: int
    rcc: int
    spi2: int
    uart_brr: dict
    # Bus address to CR2 frequency, CCR and TRISE.
    i2c: dict
    fan: Fan
    # (feedback, primary contact, optional lid, key)
    exti: tuple
    # Auto, Sleep, Favorite, Manual (where present).
    rpm: tuple
    vectors: int = 0x08008000
    early_vectors: int = 0
    timer_mhz: int = 72
    timebase: int = T5
    deadline: int = T4
    pllcfgr: int = 0
    i2c1_pin: int = 6
    high_drive: bool = False
    # Air treatment pins must stay low throughout initialization.
    inactive: tuple = ()


PRODUCTS = {
    "mb3": Product(
        26,
        0x100A,
        0x34C,
        {F4_U1: 486, F4_U6: 5833},
        {I1: (28, 140, 29), I3: (28, 140, 29)},
        Fan(T5, 2, 0, 2, rounded_ticks, rising_feedback=True),
        (0, 4, None, 7),
        (390, 660, 770, 1300, 1600, 1900, 2150)
        + (390,)
        + (390, 660, 770, 1200, 1250, 1300, 1360, 1410, 1510, 1560, 1600, 1700, 1900, 1980, 2150)
        + (770, 1600, 1900),
        vectors=0x0800C400,
        early_vectors=0x0800C200,
        timer_mhz=56,
        timebase=T2,
        pllcfgr=0x02400E08,  # HSE / 8 * 56 / 2, no PLLR output.
    ),
    "meb1": Product(
        36,
        0x100A,
        0x35C,
        {F4_U1: 625, U2: 3750},
        {I1: (36, 0x801E, 11), I3: (36, 180, 37)},
        Fan(T3, 2, 71, 3, direct_ticks, active_low=True),
        (4, 5, None, 10),
        (470, 900, 1150, 1250, 1400, 1700)
        + (470,)
        + (
            470,
            600,
            700,
            800,
            900,
            1000,
            1100,
            1200,
            1300,
            1400,
            1500,
            1550,
            1600,
            1650,
            1700,
        )
        + (900, 1150, 1400),
        pllcfgr=0x22002410,
        i2c1_pin=8,
        inactive=("PB3", "PC11"),
    ),
    "mb5": Product(
        31,
        0x001F840A,
        0x364,
        {U1: 625, U4: 3750},
        {I1: (36, 180, 37)},
        Fan(T2, 2, 71, 3, truncated_ticks, compare_offset=-1),
        (0, 4, 2, 10),
        (450, 900, 1050, 1250, 1500, 2000)
        + (450,)
        + (450, 520, 900, 1050, 1250, 1400, 1450, 1500, 1640, 1700, 1800, 2000)
        + (900, 1250, 1500),
        inactive=("PC13",),
    ),
    "vb4": Product(
        32,
        0x0804040A,
        0x364,
        {U4: 313, U2: 3750},
        {I2: (36, 180, 37)},
        Fan(T4, 3, 576, 2, slow_ticks, compare_offset=-1),
        (9, 4, 5, 7),
        (490, 860, 900, 1050, 1360, 1650)
        + (490,)
        + (490, 600, 860, 900, 1050, 1200, 1280, 1360, 1440, 1520, 1580, 1650)
        + (860, 1050, 1360),
        deadline=T3,
        high_drive=True,
        inactive=("PC13",),
    ),
    "za1": Product(
        29,
        0x0834040A,
        0x36F,
        {U2: 521, U4: 6250, U1: 12500},
        {I1: (60, 300, 60), I2: (60, 300, 60)},
        Fan(T2, 2, 960, 3, slow_ticks, compare_offset=-1),
        (0, 4, None, 7),
        (420, 640, 1250, 1410, 1700, 2150)
        + (420,)
        + (
            420,
            640,
            850,
            960,
            1030,
            1250,
            1360,
            1410,
            1510,
            1560,
            1660,
            1700,
            1850,
            1980,
            2150,
        ),
        vectors=0x08002000,
        timer_mhz=120,
        high_drive=True,
    ),
}


def llvm_nm():
    if tool := shutil.which("llvm-nm"):
        return tool
    sysroot = subprocess.check_output(
        ["rustc", "--print", "sysroot"], text=True
    ).strip()
    return next(Path(sysroot).glob("lib/rustlib/*/bin/llvm-nm"))


def motor_offset(elf):
    """Where the motor returned by init lives before take_motor moves it."""
    with elf.open("rb") as stream:
        for unit in ELFFile(stream).get_dwarf_info().iter_CUs():
            for die in unit.iter_DIEs():
                if die.tag != "DW_TAG_structure_type":
                    continue
                name = die.attributes.get("DW_AT_name")
                if name is None or name.value != b"Ports":
                    continue
                for field in die.iter_children():
                    member = field.attributes.get("DW_AT_name")
                    if member is not None and member.value == b"motor":
                        return field.attributes["DW_AT_data_member_location"].value
    raise AssertionError("Ports.motor was not found in the ELF debug information")


class Probe:
    def __init__(self, model, elf):
        self.model = model
        product = PRODUCTS[model]
        self.product = product
        self.f4 = model in F4_PINS
        self.rcc = 0x40023800 if self.f4 else 0x40021000
        self.cfgr = self.rcc + (8 if self.f4 else 4)
        self.exti = 0x40013C00 if self.f4 else 0x40010400
        self.gpio = 0x40020000 if self.f4 else 0x40010800
        self.cpu = u = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        u.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M4)
        for start, size in [
            (0x08000000, 0x100000),
            (0x20000000, 0x40000),
            (0x40000000, 0x100000),
            (0xE0000000, 0x100000),
        ]:
            u.mem_map(start, size)
        self.wr(self.rcc, 0x83)
        if self.f4:
            self.wr(self.rcc + 4, 0x24003010)
        else:
            for reg in range(self.gpio, self.gpio + 0x1000, 0x400):
                self.wr(reg, 0x44444444)
                self.wr(reg + 4, 0x44444444)
        # Pull-ups on the idle buses. Otherwise initialization enters bus
        # recovery, which needs a running time base outside this register probe.
        if self.f4:
            self.wr(self.gpio + 0x410, 3 << product.i2c1_pin)
            self.wr(self.gpio + 0x010, 1 << 8)
            self.wr(self.gpio + 0x810, 1 << 9)
        else:
            self.wr(self.gpio + 0x408, (3 << 6 if I1 in self.product.i2c else 0)
                    | (3 << 10 if I2 in self.product.i2c else 0))
        u.hook_add(UC_HOOK_MEM_READ, self.ready, begin=0x40000000, end=0x400FFFFF)
        u.hook_add(
            UC_HOOK_MEM_WRITE, self.latches, begin=self.gpio, end=self.gpio + 0xFFF
        )
        lines = subprocess.check_output([llvm_nm(), "-C", elf], text=True)
        self.symbols = {
            addr[2]: int(addr[0], 16)
            for line in lines.splitlines()
            if len(addr := line.split(maxsplit=2)) == 3
            and addr[1] in ("t", "T", "b", "B", "d", "D")
        }
        raw = elf.read_bytes()
        self.digest = hashlib.sha256(raw).hexdigest()
        entry, phoff = struct.unpack_from("<II", raw, 24)
        stride, count = struct.unpack_from("<HH", raw, 42)
        for i in range(count):
            kind, offset, _, pa, size = struct.unpack_from(
                "<5I", raw, phoff + i * stride
            )
            if kind == 1 and size:
                u.mem_write(pa, raw[offset : offset + size])
        assert self.rd(product.vectors + 4) == entry
        # A slot loader calls the early vector first. That code installs
        # the stack before branching to the ELF's normal reset entry.
        if product.early_vectors:
            self.wr(VTOR, product.early_vectors)
            entry = self.rd(product.early_vectors + 4)
            assert entry == self.symbols["__early_reset"] | 1
        u.reg_write(UC_ARM_REG_SP, self.rd(product.vectors))
        # Ports is returned indirectly. Capture the caller's destination at
        # init entry and stop upon return before the first bus transaction.
        start = self.symbols[INIT]
        u.emu_start(entry, start, count=2_000_000)
        assert u.reg_read(UC_ARM_REG_PC) == start, (
            "boot did not reach port initialization"
        )
        if product.early_vectors:
            assert self.rd(VTOR) == product.vectors
        self.drive_state = u.reg_read(UC_ARM_REG_R0) + motor_offset(elf)
        after_init = u.reg_read(UC_ARM_REG_LR) & ~1
        u.emu_start(start | 1, after_init, count=2_000_000)
        assert u.reg_read(UC_ARM_REG_PC) == after_init, (
            f"port initialization did not return (pc={u.reg_read(UC_ARM_REG_PC):#x})"
        )
        assert not self.rd(product.deadline) & 1, "deadline armed before first drive"

    def rd(self, addr):
        return int.from_bytes(self.cpu.mem_read(addr, 4), "little")

    def wr(self, addr, value):
        self.cpu.mem_write(addr, struct.pack("<I", value))

    def latches(self, _cpu, _access, addr, _size, value, _ctx):
        bsrr = 24 if self.f4 else 16
        if addr % 1024 == bsrr:
            set_bits, clear_bits = value & 0xFFFF, value >> 16
            self.wr(addr - 4, (self.rd(addr - 4) | set_bits) & ~clear_bits)
            for name in self.product.inactive:
                if addr == self.port(name) + bsrr:
                    assert not set_bits & (1 << int(name[2:])), name

    def port(self, name):
        return self.gpio + (ord(name[1]) - ord("A")) * 1024

    def ready(self, _cpu, _access, addr, _size, _value, _ctx):
        # Model only ready bits and idle UARTs. Firmware supplies every
        # clock selection and divider, including GD32 extended multipliers.
        if addr == self.rcc:
            cr = self.rd(addr)
            self.wr(addr, (cr & ~0x2A020002) | ((cr & 0x15010001) << 1))
        elif self.f4 and addr == self.rcc + 0x74:
            # LSI follows the enable bit in RCC_CSR.
            self.wr(addr, (self.rd(addr) & ~2) | ((self.rd(addr) & 1) << 1))
        elif addr == self.cfgr:
            self.wr(addr, (self.rd(addr) & ~12) | ((self.rd(addr) & 3) << 2))
        elif addr == 0x40007004:
            self.wr(addr, self.rd(0x40007000) & 0x30000)
        elif addr in self.product.uart_brr:
            self.wr(addr, 0xC0)

    def pins(self):
        seen = set()
        expected = (F4_PINS if self.f4 else F1_PINS)[self.model]
        for mode, group in expected.items():
            for name in group.split():
                port = self.port(name)
                i = int(name[2:])
                if self.f4:
                    kind = self.rd(port) >> (i * 2) & 3
                    af = self.rd(port + 32 + 4 * (i // 8)) >> (4 * (i % 8)) & 15
                    actual = (
                        ("in", "out", af, "analog")[kind],
                        self.rd(port + 12) >> (i * 2) & 3,
                        self.rd(port + 8) >> (i * 2) & 3,
                        self.rd(port + 4) >> i & 1,
                    )
                else:
                    actual = self.rd(port + 4 * (i // 8)) >> (4 * (i % 8)) & 15
                assert mode == actual, (self.model, name, mode, actual)
                high = bool(self.rd(port + (20 if self.f4 else 12)) & (1 << i))
                assert high == (name in HIGH[self.model].split()), (
                    self.model,
                    name,
                    high,
                )
                seen.add(name)
        assert len(seen) == self.product.pin_count
        exticr = 0x40013808 if self.f4 else 0x40010008
        assert tuple(self.rd(exticr + 4 * i) for i in range(3)) == EXTICR[self.model]
        # Verify each selected EXTI line is unmasked.
        mask = sum(1 << n for n in self.product.exti if n is not None)
        assert self.rd(self.exti) & mask == mask

    def vector(self, irq, symbol):
        handler = self.symbols[symbol]
        assert handler != self.symbols["DefaultHandler"], symbol
        vector = self.product.vectors + 4 * (16 + irq)
        assert self.rd(vector) == handler | 1, symbol

    def divisors(self):
        p = self.product
        timebase = p.timebase
        time_irq = (28, "TIM2") if timebase == T2 else (50, "TIM5")
        self.vector(*time_irq)
        self.vector(15, "DMA1_STREAM4" if self.f4 else "DMA1_CHANNEL5")
        assert self.rd(self.cfgr) == p.rcc, hex(self.rd(self.cfgr))
        if self.f4:
            assert self.rd(self.rcc + 4) == p.pllcfgr
        if self.f4 and U2 in p.uart_brr:
            assert self.rd(U2 + 12) & 12 == 4
        if p.high_drive:
            assert self.rd(0x40007000) & 0x3C000 == 0x3C000
        if not self.f4:
            assert self.rd(0x40010004) == 0x02000000
        assert self.rd(timebase + 40) == p.timer_mhz - 1
        assert self.rd(timebase) & 1
        assert self.rd(0x40003800) == p.spi2
        uart_irqs = {
            F4_U1: (37, "USART1"),
            F4_U6: (71, "USART6"),
            U1: (37, "USART1"),
            U2: (38, "USART2"),
            U4: (52, "UART4"),
        }
        for uart, brr in p.uart_brr.items():
            self.vector(*uart_irqs[uart])
            assert self.rd(uart + 8) == brr
            assert self.rd(uart + 12) & 0x20, "RXNE interrupt disabled"
        for bus, expected in p.i2c.items():
            assert (
                self.rd(bus + 4) & 63,
                self.rd(bus + 28),
                self.rd(bus + 32),
            ) == expected

    def call(self, symbol, r0=0, r1=0):
        u = self.cpu
        sentinel = 0x08000000
        u.reg_write(UC_ARM_REG_R0, r0)
        u.reg_write(UC_ARM_REG_R1, r1)
        u.reg_write(UC_ARM_REG_LR, sentinel | 1)
        u.emu_start(self.symbols[symbol] | 1, sentinel, count=100000)
        assert u.reg_read(UC_ARM_REG_PC) == sentinel, symbol
        return u.reg_read(UC_ARM_REG_R0)

    def edge(self, line, others=0):
        irq, suffix = (
            (6 + line, str(line))
            if line < 5
            else (23, "9_5")
            if line < 10
            else (40, "15_10")
        )
        symbol = "EXTI" + suffix
        self.vector(irq, symbol)
        self.wr(self.exti + 20, (1 << line) | others)
        self.call(symbol)
        assert self.rd(self.exti + 20) == (1 << line) | others
        self.wr(self.exti + 20, 0)  # W1C

    def stopped(self):
        timer, channel = self.product.fan.timer, self.product.fan.channel
        return not self.rd(timer) & 1 and not self.rd(timer + 32) & (
            1 << (4 * channel - 4)
        )

    def motor(self):
        p = self.product
        timer, channel, psc = p.fan.timer, p.fan.channel, p.fan.psc
        fg, door, lid, key = p.exti
        rising = p.fan.rising_feedback
        assert bool(self.rd(self.exti + 8) & (1 << fg)) == rising
        assert bool(self.rd(self.exti + 12) & (1 << fg)) != rising
        assert self.stopped()
        self.call(FEED, self.drive_state)
        assert self.rd(timer + 8) & 0x77 == ((p.fan.trigger << 4) | 5)
        for rpm in p.rpm:
            assert self.call(DRIVE, self.drive_state, rpm) == rpm, "incorrect applied speed"
            ticks = p.fan.ticks(rpm)
            assert (
                self.rd(timer + 40),
                self.rd(timer + 44),
                self.rd(timer + 48 + channel * 4),
            ) == (psc, ticks - 1, ticks // 2 + p.fan.compare_offset)
            assert self.rd(timer) & 1
            mode = self.rd(timer + (0x18 if channel == 2 else 0x1C))
            assert mode >> (12 if channel == 2 else 4) & 7 == 6  # PWM1
            assert self.rd(timer + 32) >> (4 * (channel - 1)) & 3 == (
                3 if p.fan.active_low else 1
            )
        assert self.call(DRIVE, self.drive_state, 0) == 0
        assert self.stopped()
        self.call(DRIVE, self.drive_state, 900)
        # 225 feedback edges per second correspond to 900 RPM.
        # Include the key in simultaneous pending events if it shares EXTI9_5.
        other = (1 << key) if 5 <= key <= 9 and 5 <= fg <= 9 else 0
        for _ in range(225):
            self.edge(fg, other)
        # The atomic pulse total is the first word of the current Events layout.
        assert self.rd(self.symbols[EVENTS]) == 225 and not self.stopped()
        # Restore the same running state between independent fault cases.
        cpu = self.cpu
        state = cpu.context_save()
        ram = bytes(cpu.mem_read(0x20000000, 0x40000))
        regs = bytes(cpu.mem_read(0x40000000, 0x20000))
        for line in (door, lid):
            if line is None:
                continue
            assert self.rd(self.exti + 8) & (1 << line)
            self.edge(line)
            assert self.stopped()
            assert self.call(DRIVE, self.drive_state, 1400) == 0, "reported motion after EXTI stop"
            assert self.stopped()
            cpu.context_restore(state)
            cpu.mem_write(0x20000000, ram)
            cpu.mem_write(0x40000000, regs)
        timer, psc = p.deadline, p.timer_mhz * 10 - 1
        irq = (29, "TIM3") if timer == T3 else (30, "TIM4")
        assert self.rd(timer + 40) == psc and self.rd(timer + 44) == 1999
        assert self.rd(timer) & 9 == 9 and self.rd(timer + 12) & 3 == 3
        self.vector(*irq)
        self.wr(timer + 16, 1)
        self.wr(timer, self.rd(timer) & ~1)
        # The handler does not return. The reset it asks for is in the scenarios.
        cpu.reg_write(UC_ARM_REG_LR, 0x08000001)
        try:
            cpu.emu_start(self.symbols[irq[1]] | 1, 0x08000000, count=100000)
        except UcError:
            pass
        assert cpu.reg_read(UC_ARM_REG_PC) != 0x08000000
        assert self.stopped()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("models", nargs="*", default=list(PRODUCTS))
    parser.add_argument("--target-dir", type=Path, default=Path("target"))
    args = parser.parse_args()
    if not __debug__:
        parser.error("this test uses assertions, use Python without -O")
    for model in args.models:
        elf = (
            args.target_dir / f"{model}/thumbv7em-none-eabihf/release/purifier"
        )
        probe = Probe(model, elf)
        probe.pins()
        probe.divisors()
        probe.motor()
        print(
            f"PASS {model} pins={probe.product.pin_count} motor={len(probe.product.rpm)} "
            f"fg=225 contacts={1 + int(probe.product.exti[2] is not None)} "
            f"deadline=20 sha256={probe.digest}"
        )


if __name__ == "__main__":
    main()
