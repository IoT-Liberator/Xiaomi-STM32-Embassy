// Embassy time on TIM5, which every board leaves free. The registers are the same on both
// families, so there is one driver. After embassy-stm32's own for 16-bit timers.
use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicU32, Ordering};
use core::task::Waker;
use critical_section::{CriticalSection, Mutex};
use embassy_time_queue_utils::Queue;

const TIM5: usize = 0x4000_0C00;
const CR1: usize = 0;
const DIER: usize = 0x0C;
const SR: usize = 0x10;
const EGR: usize = 0x14;
const CNT: usize = 0x24;
const PSC: usize = 0x28;
const ARR: usize = 0x2C;
const CCR1: usize = 0x34;
const CCR2: usize = 0x38;

fn rd(r: usize) -> u32 {
    unsafe { ((TIM5 + r) as *const u32).read_volatile() }
}
fn wr(r: usize, v: u32) {
    unsafe { ((TIM5 + r) as *mut u32).write_volatile(v) }
}

struct Driver {
    period: AtomicU32,
    alarm: Mutex<Cell<u64>>,
    queue: Mutex<RefCell<Queue>>,
}
embassy_time_driver::time_driver_impl!(static DRIVER: Driver = Driver {
    period: AtomicU32::new(0),
    alarm: Mutex::new(Cell::new(u64::MAX)),
    queue: Mutex::new(RefCell::new(Queue::new())),
});

/// `clock`: what the timer counts. Its clock is on.
pub fn start(clock: u32) {
    wr(CR1, 0);
    wr(PSC, clock / embassy_time_driver::TICK_HZ as u32 - 1);
    wr(ARR, 0xFFFF);
    wr(CR1, 1 << 2);
    wr(EGR, 1);
    wr(SR, 0);
    wr(CCR1, 0x8000);
    wr(DIER, 0b11);
    wr(CR1, 1);
}

pub fn on_interrupt() {
    critical_section::with(|cs| {
        let (sr, dier) = (rd(SR), rd(DIER));
        wr(SR, !sr);
        if sr & 1 != 0 {
            DRIVER.next_period(cs);
        }
        if sr & 2 != 0 {
            DRIVER.next_period(cs);
        }
        if sr & dier & 4 != 0 {
            DRIVER.trigger(cs);
        }
    });
}

impl Driver {
    fn next_period(&self, cs: CriticalSection) {
        let period = self.period.load(Ordering::Relaxed) + 1;
        self.period.store(period, Ordering::Relaxed);
        if self.alarm.borrow(cs).get() < (u64::from(period) << 15) + 0xC000 {
            wr(DIER, rd(DIER) | 4);
        }
    }
    fn trigger(&self, cs: CriticalSection) {
        use embassy_time_driver::Driver as _;
        let mut q = self.queue.borrow(cs).borrow_mut();
        let mut next = q.next_expiration(self.now());
        while !self.set(cs, next) {
            next = q.next_expiration(self.now());
        }
    }
    fn set(&self, cs: CriticalSection, at: u64) -> bool {
        use embassy_time_driver::Driver as _;
        self.alarm.borrow(cs).set(at);
        let now = self.now();
        if at > now {
            wr(CCR2, at as u32 & 0xFFFF);
            let soon = at - now < 0xC000;
            wr(DIER, rd(DIER) & !4 | if soon { 4 } else { 0 });
            if at > self.now() {
                return true;
            }
        }
        wr(DIER, rd(DIER) & !4);
        self.alarm.borrow(cs).set(u64::MAX);
        false
    }
}
impl embassy_time_driver::Driver for Driver {
    fn now(&self) -> u64 {
        let period = self.period.load(Ordering::Relaxed);
        core::sync::atomic::compiler_fence(Ordering::Acquire);
        let cnt = rd(CNT);
        (u64::from(period) << 15) + u64::from(cnt ^ ((period & 1) << 15))
    }
    fn schedule_wake(&self, at: u64, waker: &Waker) {
        critical_section::with(|cs| {
            let mut q = self.queue.borrow(cs).borrow_mut();
            if q.schedule_wake(at, waker) {
                let mut next = q.next_expiration(embassy_time_driver::Driver::now(self));
                while !self.set(cs, next) {
                    next = q.next_expiration(embassy_time_driver::Driver::now(self));
                }
            }
        });
    }
}

/// The entry of the vector table.
pub extern "C" fn on_interrupt_c() {
    on_interrupt()
}

#[unsafe(no_mangle)]
fn __uni_time(clock: u32) {
    start(clock);
}
