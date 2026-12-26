"""The peripheral registers of the STM32F412 that the stock bootloader and our start-up code use.

``Machine`` inherits them: each access to a peripheral address comes here. Most registers keep
what was written; flash, UARTs, clocks, SysTick, NVIC and the reset request do more.
"""
from __future__ import annotations

from . import flash as fl
from .flash import BOOT_END
from .outcome import Outcome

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


def periph_name(addr: int) -> str:
    return PERIPH.get(addr & ~0x3FF, '?%08X' % (addr & ~0x3FF))


class Usart:
    def __init__(self, name):
        self.name, self.rx, self.tx = name, [], bytearray()
        self.regs = {}


class Registers:
    """The part of ``Machine`` behind its peripheral addresses. The state is set up there."""

    def _touch(self, addr, kind):
        self.touched.setdefault(periph_name(addr), set()).add(kind)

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
