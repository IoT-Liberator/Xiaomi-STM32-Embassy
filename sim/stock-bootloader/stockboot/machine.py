"""Unicorn model of the STM32F412 as far as the stock bootloader exercises it.

Our own code. It loads a flash image supplied by the caller and embeds nothing from the
stock firmware; addresses of stock routines appear only as documented facts (``STOCK``).

Virtual time is counted in *units*: one unit per two bytes of executed code, which is one
unit per narrow Thumb instruction. It is not a cycle count. SysTick is driven from it, so
millisecond figures are HAL ticks as the bootloader itself would count them, not wall time.
"""
from __future__ import annotations

import hashlib
import struct
from dataclasses import dataclass, field

from unicorn import (UC_ARCH_ARM, UC_HOOK_BLOCK, UC_HOOK_MEM_WRITE,
                     UC_MODE_MCLASS, UC_MODE_THUMB, Uc, UcError)
from unicorn.arm_const import (UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_PRIMASK, UC_ARM_REG_R0,
                               UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_R12,
                               UC_ARM_REG_SP, UC_ARM_REG_XPSR, UC_ARM_REG_CONTROL)

from . import flash as fl

RAM_BASE, RAM_SIZE = 0x20000000, 0x40000
BOOT_END = 0x08008000          # first address outside the bootloader code sectors 0-1
PERIPH = {
    0x40000000: 'TIM2', 0x40000400: 'TIM3', 0x40000800: 'TIM4', 0x40000C00: 'TIM5',
    0x40002800: 'RTC', 0x40002C00: 'WWDG', 0x40003000: 'IWDG', 0x40003800: 'SPI2',
    0x40004400: 'USART2', 0x40004800: 'USART3', 0x40005400: 'I2C1', 0x40007000: 'PWR',
    0x40010000: 'TIM1', 0x40011000: 'USART1', 0x40011400: 'USART6', 0x40012000: 'ADC1',
    0x40013800: 'SYSCFG', 0x40013C00: 'EXTI', 0x40020000: 'GPIOA', 0x40020400: 'GPIOB',
    0x40020800: 'GPIOC', 0x40020C00: 'GPIOD', 0x40021C00: 'GPIOH', 0x40023000: 'CRC',
    0x40023800: 'RCC', 0x40023C00: 'FLASH', 0x40026000: 'DMA1', 0x40026400: 'DMA2',
    0xE000E000: 'SCS', 0xE000EC00: 'SCS', 0xE000E400: 'SCS', 0xE000E800: 'SCS',
}
USARTS = {0x40011000: 'USART1', 0x40004400: 'USART2', 0x40004800: 'USART3', 0x40011400: 'USART6'}
SYST_CSR, SYST_RVR, SYST_CVR = 0xE000E010, 0xE000E014, 0xE000E018
VTOR, AIRCR, ICSR = 0xE000ED08, 0xE000ED0C, 0xE000ED04
NVIC_ISER, NVIC_ICER = 0xE000E100, 0xE000E180
IWDG_KR = 0x40003000
EXC_RETURN = 0xFFFFFFF9

# Facts about the stock bootloader (addresses only), see docs/rust-rewrite/STOCK_BOOTLOADER.md.
STOCK = {
    'busy_loop': 0x0800410C,        # r0 = iteration count; three instructions, eight bytes
    'busy_loop_units': 4,           # units per iteration under this model's clock
}


def periph_name(addr: int) -> str:
    return PERIPH.get(addr & ~0x3FF, '?%08X' % (addr & ~0x3FF))


@dataclass
class Outcome:
    kind: str                       # APP_ENTERED RESET_REQUESTED HANG FAULT LIMIT STOPPED
    pc: int = 0
    detail: str = ''
    handoff: dict = field(default_factory=dict)

    def __repr__(self):
        return 'Outcome(%s pc=%08X %s)' % (self.kind, self.pc, self.detail)


class Usart:
    def __init__(self, name):
        self.name, self.rx, self.tx = name, [], bytearray()
        self.regs = {}


class Machine:
    """One power-on life of the MCU. ``reboot()`` gives the next life on the same flash."""

    def __init__(self, flash_image: bytes, ram_fill: int = 0, fast_delay: bool = True, host=None,
                 tick_scale: int = 1, gpio_idr: int = 0, stop_at_app: bool = True):
        self.flash = fl.Flash(flash_image)
        self.boot_image = bytes(flash_image[:BOOT_END - fl.BASE])
        self.ram_fill, self.fast_delay, self.host = ram_fill, fast_delay, host
        # tick_scale > 1 shortens the SysTick period in units, i.e. models a slower CPU so that
        # millisecond timeouts cost fewer emulated instructions. HAL time stays exact in ticks.
        self.tick_scale = tick_scale
        self.boots = 0
        self.stop_at_app = stop_at_app   # False lets application code run (synthetic or one stock routine)
        self.gpio_idr = gpio_idr         # level presented on every GPIO input pin
        # Model a power cut: stop right after the Nth flash erase/program of the current boot.
        self.cut_after_flash_events: int | None = None
        self._power_on()

    # ---------------------------------------------------------------- set-up
    def _power_on(self):
        self.boots += 1
        uc = self.uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        uc.mem_map(fl.BASE, fl.SIZE)
        uc.mem_write(fl.BASE, bytes(self.flash.data))
        uc.mem_map(RAM_BASE, RAM_SIZE)
        if self.ram_fill:
            uc.mem_write(RAM_BASE, bytes([self.ram_fill]) * RAM_SIZE)
        # Peripherals are true MMIO callbacks: every access reaches the model, nothing is cached.
        for base, size in ((0x40000000, 0x100000), (0x42000000, 0x2000000), (0xE0000000, 0x100000)):
            uc.mmio_map(base, size, self._mmio_read, base, self._mmio_write, base)
        self.reg: dict[int, int] = {}
        self.usart = {base: Usart(name) for base, name in USARTS.items()}
        self.time = 0
        self.next_tick = None
        self.ticks = 0
        self.in_handler = False
        self.touched: dict[str, set] = {}
        self.unmodelled: list[str] = []
        self.iwdg: list[tuple[int, int, int]] = []      # (time, pc, key)
        self.vtor_writes: list[int] = []
        self.irq_enables: set[int] = set()
        self.delays: list[tuple[int, int]] = []          # (caller lr, iterations)
        self.tx_log: list[tuple[int, str, int, int]] = []  # (time, usart, lr-less pc, byte)
        self._stop: Outcome | None = None
        self._last_block = (None, 0)
        self._spin = 0
        self._limit = 1 << 62
        self._pending_fix: list[tuple[int, int]] = []
        self.idr_reads: list[tuple[int, int]] = []       # (pc, address) of GPIO input reads
        self.app_blocks = 0
        self._boot_event_start = len(self.flash.events)
        uc.hook_add(UC_HOOK_MEM_WRITE, self._flash_write, begin=fl.BASE, end=fl.BASE + fl.SIZE - 1)
        uc.hook_add(UC_HOOK_BLOCK, self._block)
        sp, pc = struct.unpack('<II', bytes(self.flash.data[:8]))
        uc.reg_write(UC_ARM_REG_SP, sp)
        self.reset_sp = sp
        self._pc = pc | 1

    def reboot(self, keep_ram: bool = False):
        """Reset peripherals and CPU; optionally retain RAM as on a system reset."""
        ram = bytes(self.uc.mem_read(RAM_BASE, RAM_SIZE)) if keep_ram else None
        self._sync_flash()
        self._power_on()
        if ram is not None:
            self.uc.mem_write(RAM_BASE, ram)

    # ---------------------------------------------------------------- helpers
    def _pcreg(self):
        return self.uc.reg_read(UC_ARM_REG_PC)

    def _touch(self, addr, kind):
        self.touched.setdefault(periph_name(addr), set()).add(kind)

    def _tick_period(self):
        return max(1, (self.reg.get(SYST_RVR, 0) + 1) // self.tick_scale)

    def _sync_flash(self):
        for addr, size in self._pending_fix:
            off = addr - fl.BASE
            self.uc.mem_write(addr, bytes(self.flash.data[off:off + size]))
        self._pending_fix.clear()

    def flash_bytes(self) -> bytes:
        self._sync_flash()
        return bytes(self.flash.data)

    def flash_hash(self) -> str:
        return hashlib.sha256(self.flash_bytes()).hexdigest()

    def boot_events(self):
        return self.flash.events[self._boot_event_start:]

    # ---------------------------------------------------------------- hooks
    def _block(self, uc, addr, size, _):
        self.time += size // 2
        if self.time >= self._limit:
            uc.emu_stop()
        if self._pending_fix:        # make flash hold the modelled value before any later block reads it
            self._sync_flash()
        if addr >= BOOT_END:
            self.app_blocks += 1
        if addr >= BOOT_END and addr < fl.BASE + fl.SIZE and self.stop_at_app:
            self._stop = Outcome('APP_ENTERED', addr, handoff=self._handoff(addr))
            uc.emu_stop()
            return
        if size == 2 and self._last_block == (addr, 2) and not self.in_handler:
            self._spin += 1
            if self._spin > 2000 or not self._irq_possible():
                self._stop = Outcome('HANG', addr, 'branch-to-self in thread mode')
                uc.emu_stop()
                return
        elif not self.in_handler:
            self._spin = 0
            self._last_block = (addr, size)
        if addr == STOCK['busy_loop'] and self.fast_delay:
            iters = uc.reg_read(UC_ARM_REG_R0)
            self.delays.append((uc.reg_read(UC_ARM_REG_LR) & ~1, iters))
            if iters > 1:
                self.time += (iters - 1) * STOCK['busy_loop_units']
                uc.reg_write(UC_ARM_REG_R0, 1)
        if self.next_tick is not None and self.time >= self.next_tick and not self.in_handler:
            if self.reg.get(SYST_CSR, 0) & 2 and not uc.reg_read(UC_ARM_REG_PRIMASK) & 1:
                self._want_tick = True
                uc.emu_stop()

    def _irq_possible(self):
        return bool(self.reg.get(SYST_CSR, 0) & 2) or bool(self.irq_enables)

    def _flash_write(self, uc, access, addr, size, value, _):
        pc = self._pcreg()
        before = len(self.flash.events)
        self.flash.program(addr, size, value & ((1 << (8 * size)) - 1), self.time, pc)
        self._pending_fix.append((addr, size))
        self._flash_event_check(before)

    def _flash_event_check(self, before):
        if self.cut_after_flash_events is not None and len(self.flash.events) > before:
            if len(self.flash.events) - self._boot_event_start >= self.cut_after_flash_events:
                self._stop = Outcome('POWER_CUT', self._pcreg(), 'after flash event %d' % self.cut_after_flash_events)
                self.uc.emu_stop()

    def _mmio_read(self, uc, offset, size, base):
        addr = base + offset
        if base == 0x42000000:
            target = 0x40000000 + ((offset // 32) & ~3)
            bit = ((offset // 32) & 3) * 8 + (offset % 32) // 4
            return (self._read_reg(target) >> bit) & 1
        value = self._read_reg(addr & ~3) & 0xFFFFFFFF
        return (value >> ((addr & 3) * 8)) & ((1 << (size * 8)) - 1)

    def _read_reg(self, a):
        self._touch(a, 'r')
        v = self.reg.get(a, 0)
        base = a & ~0x3FF
        if base == fl.REGS:
            self._sync_flash()
            return self.flash.read_reg(a - fl.REGS)
        if base in self.usart:
            u, off = self.usart[base], a - base
            if off == 0:
                return 0xC0 | (0x20 if u.rx else 0)
            if off == 4:
                return u.rx.pop(0) if u.rx else 0
            return v
        if 0x40020000 <= base <= 0x40021C00 and a - base == 0x10:
            self.idr_reads.append((self._pcreg(), a))
            return self.gpio_idr & 0xFFFF
        if a == 0x40023800:                       # RCC_CR: ready follows on
            return v | ((v & 0x01010001) << 1) | 0x3
        if a == 0x40023808:                       # RCC_CFGR: SWS follows SW
            return (v & ~0xC) | ((v & 3) << 2)
        if a in (0x40023870, 0x40023874):         # BDCR / CSR oscillators ready
            return v | ((v & 1) << 1)
        if a == 0x40007004:                       # PWR_CSR: regulator ready flags
            return v | 0x4000 | 0x10000 | 0x20000
        if a == SYST_CSR:
            flag = 0x10000 if (self.next_tick is not None and self.time >= self.next_tick and not v & 2) else 0
            if flag:
                self.next_tick += self._tick_period()
            return v | flag
        if a == SYST_CVR:
            if self.next_tick is None:
                return 0
            return max(0, self.next_tick - self.time) & 0xFFFFFF
        if a == VTOR:
            return v
        return v

    def _mmio_write(self, uc, offset, size, value, base):
        addr = base + offset
        pc = self._pcreg()
        if base == 0x42000000:
            target = 0x40000000 + ((offset // 32) & ~3)
            bit = ((offset // 32) & 3) * 8 + (offset % 32) // 4
            cur = self.reg.get(target, 0)
            self._write_reg(target, (cur & ~(1 << bit)) | ((value & 1) << bit), pc)
            return
        a = addr & ~3
        if size != 4:
            sh = (addr & 3) * 8
            mask = ((1 << (size * 8)) - 1) << sh
            value = (self.reg.get(a, 0) & ~mask) | ((value << sh) & mask)
        self._write_reg(a, value & 0xFFFFFFFF, pc)

    def _write_reg(self, a, value, pc):
        self._touch(a, 'w')
        base = a & ~0x3FF
        if base == fl.REGS:
            before = len(self.flash.events)
            self.flash.write_reg(a - fl.REGS, value, self.time, pc)
            if len(self.flash.events) > before:
                ev = self.flash.events[-1]
                self.uc.mem_write(ev.address, b'\xff' * ev.size)
                self.uc.ctl_remove_cache(ev.address, ev.address + ev.size) if ev.address < BOOT_END else None
                self._flash_event_check(before)
            return
        if base in self.usart:
            u, off = self.usart[base], a - base
            if off == 4:
                u.tx.append(value & 0xFF)
                self.tx_log.append((self.time, u.name, pc, value & 0xFF))
                if self.host is not None:
                    self.host.on_tx(self, u, value & 0xFF)
                return
            u.regs[off] = value
            self.reg[a] = value
            return
        if a == IWDG_KR:
            self.iwdg.append((self.time, pc, value & 0xFFFF))
        elif a == SYST_CSR:
            if value & 1 and self.next_tick is None:
                self.next_tick = self.time + self._tick_period()
            elif not value & 1:
                self.next_tick = None
        elif a == VTOR:
            self.vtor_writes.append(value)
        elif a == AIRCR:
            if (value >> 16) == 0x05FA and value & 4:
                self._stop = Outcome('RESET_REQUESTED', pc)
                self.uc.emu_stop()
        elif NVIC_ISER <= a < NVIC_ISER + 0x20:
            for bit in range(32):
                if value >> bit & 1:
                    self.irq_enables.add((a - NVIC_ISER) * 8 + bit)
            return
        elif NVIC_ICER <= a < NVIC_ICER + 0x20:
            for bit in range(32):
                if value >> bit & 1:
                    self.irq_enables.discard((a - NVIC_ICER) * 8 + bit)
            return
        elif base == 0x40020000 or 0x40020000 <= base <= 0x40021C00:
            if a - base == 0x18:                  # GPIO BSRR -> ODR
                odr = self.reg.get(base + 0x14, 0)
                self.reg[base + 0x14] = (odr | (value & 0xFFFF)) & ~(value >> 16)
        self.reg[a] = value

    # ---------------------------------------------------------------- exceptions
    def _enter_systick(self):
        uc = self.uc
        self.ticks += 1
        self.next_tick += self._tick_period()
        if self.next_tick < self.time:            # ticks lost during a fast-forwarded delay
            self.lost_ticks = getattr(self, 'lost_ticks', 0) + (self.time - self.next_tick) // (self._tick_period())
            self.next_tick = self.time + self._tick_period()
        old_sp = uc.reg_read(UC_ARM_REG_SP)
        pad = old_sp & 4                          # STKALIGN: keep the frame 8-byte aligned
        sp = old_sp - pad - 32
        frame = [uc.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3,
                                          UC_ARM_REG_R12, UC_ARM_REG_LR)]
        frame += [self._pc & ~1, (uc.reg_read(UC_ARM_REG_XPSR) & ~(1 << 9)) | (1 << 24) | (pad << 7)]
        uc.mem_write(sp, struct.pack('<8I', *frame))
        uc.reg_write(UC_ARM_REG_SP, sp)
        uc.reg_write(UC_ARM_REG_LR, EXC_RETURN)
        table = self.reg.get(VTOR, 0) or fl.BASE
        self._pc = struct.unpack('<I', bytes(uc.mem_read(table + 15 * 4, 4)))[0]
        self.in_handler = True

    def _exit_handler(self):
        uc = self.uc
        sp = uc.reg_read(UC_ARM_REG_SP)
        r0, r1, r2, r3, r12, lr, pc, xpsr = struct.unpack('<8I', bytes(uc.mem_read(sp, 32)))
        for r, v in ((UC_ARM_REG_R0, r0), (UC_ARM_REG_R1, r1), (UC_ARM_REG_R2, r2), (UC_ARM_REG_R3, r3),
                     (UC_ARM_REG_R12, r12), (UC_ARM_REG_LR, lr), (UC_ARM_REG_XPSR, xpsr & ~(1 << 9))):
            uc.reg_write(r, v)
        uc.reg_write(UC_ARM_REG_SP, sp + 32 + (4 if xpsr & (1 << 9) else 0))
        self._pc = pc | 1
        self.in_handler = False

    # ---------------------------------------------------------------- running
    def run(self, max_units: int = 400_000_000) -> Outcome:
        uc = self.uc
        limit = self._limit = self.time + max_units
        while True:
            self._stop = None
            self._want_tick = False
            try:
                uc.emu_start(self._pc | 1, 0xFFFFFFF0)
            except UcError as exc:
                pc = self._pcreg()
                if self.in_handler and pc & ~1 == EXC_RETURN & ~1:
                    self._exit_handler()
                    continue
                self._sync_flash()
                return Outcome('FAULT', pc, str(exc))
            self._pc = self._pcreg() | 1
            if self._stop is not None:
                self._sync_flash()
                return self._stop
            if self._want_tick:
                self._enter_systick()
            elif self.time < limit and self._sleeping():
                # WFI: nothing executes until the next interrupt, and only SysTick is modelled.
                if self.next_tick is not None and self.reg.get(SYST_CSR, 0) & 2 \
                        and not uc.reg_read(UC_ARM_REG_PRIMASK) & 1:
                    self.time = max(self.time, self.next_tick)
                    self._enter_systick()
                else:
                    self.time = limit
            if self.time >= limit:
                self._sync_flash()
                return Outcome('LIMIT', self._pc & ~1)

    def _sleeping(self):
        """True when the emulator stopped by itself behind a WFI instruction (the stock bootloader
        executes none; the stand-in of sim/standin waits for its tick this way)."""
        pc = self._pc & ~1
        if self.in_handler or not fl.BASE + 2 <= pc <= fl.BASE + fl.SIZE:
            return False
        return bytes(self.uc.mem_read(pc - 2, 2)) == b'\x30\xbf'

    def _handoff(self, pc):
        uc = self.uc
        return {
            'pc': pc, 'sp': uc.reg_read(UC_ARM_REG_SP), 'lr': uc.reg_read(UC_ARM_REG_LR),
            'vtor': self.reg.get(VTOR, 0), 'primask': uc.reg_read(UC_ARM_REG_PRIMASK),
            'control': uc.reg_read(UC_ARM_REG_CONTROL), 'systick_ctrl': self.reg.get(SYST_CSR, 0),
            'irq_enables': sorted(self.irq_enables), 'in_handler': self.in_handler,
            'rcc_cr': self.reg.get(0x40023800, 0), 'rcc_pllcfgr': self.reg.get(0x40023804, 0),
            'rcc_cfgr': self.reg.get(0x40023808, 0), 'rcc_ahb1enr': self.reg.get(0x40023830, 0),
            'rcc_apb1enr': self.reg.get(0x40023840, 0), 'rcc_apb2enr': self.reg.get(0x40023844, 0),
            'flash_locked': bool(self.flash.cr & fl.LOCK), 'iwdg_keys': [k for _, _, k in self.iwdg],
            'time': self.time, 'ticks': self.ticks,
        }


def run_until_stable(machine: Machine, max_boots: int = 6, max_units: int = 400_000_000):
    """Follow resets. Returns (boots, verdict); each boot is (Outcome, flash events of that boot)."""
    boots, seen = [], {}
    while len(boots) < max_boots:
        out = machine.run(max_units)
        boots.append((out, list(machine.boot_events())))
        if out.kind != 'RESET_REQUESTED':
            return boots, out.kind
        key = (machine.flash_hash(), len(boots[-1][1]))
        if key in seen:
            return boots, 'RESET_LOOP'
        seen[key] = len(boots)
        machine.reboot()
    return boots, 'MAX_BOOTS'
