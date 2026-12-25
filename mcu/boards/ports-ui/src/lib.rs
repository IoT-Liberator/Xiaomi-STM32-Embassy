//! The boards of both families behind one face. The first stage asks the chip what it is,
//! everything else goes to the ports that were built for it.
#![no_std]
mod time;
mod vectors;

use purifier_core::profile::Rpm;
pub use ports_st::Kind;

const ST: u32 = 0x441;
const GD: u32 = 0x414;

/// The chip, from its debug block, which both families have at the same place.
#[inline(always)]
fn st() -> bool {
    // SAFETY: a register that can always be read.
    match unsafe { (0xE004_2000 as *const u32).read_volatile() } & 0xFFF {
        ST => true,
        GD => false,
        _ => st_by_name(),
    }
}

/// A chip with another number. The loader has taken this file, and each family's files
/// name their board at a place of their own.
#[cold]
#[inline(never)]
fn st_by_name() -> bool {
    use slot_image::product::{TAG_LEN, Target, tag_at};
    let has = |f412, boards: [Target; 3]| {
        let at = tag_at(f412) as *const u8;
        boards.iter().any(|board| {
            let tag = board.tag();
            // SAFETY: flash that every chip in question has.
            (0..TAG_LEN).all(|n| unsafe { at.add(n).read_volatile() } == tag[n])
        })
    };
    if has(false, [Target::Mb5, Target::Vb4, Target::Za1]) {
        return false;
    }
    if has(true, [Target::Mb3, Target::Mb5a, Target::Meb1]) {
        return true;
    }
    // Nothing is driven when nobody knows the chip.
    loop {
        cortex_m::asm::nop();
    }
}

macro_rules! chip {
    ($m:ident => $e:expr) => {
        if st() {
            use ports_st as $m;
            $e
        } else {
            use ports_gd as $m;
            $e
        }
    };
}
macro_rules! both {
    ($s:expr, $p:ident => $e:expr) => {
        match $s {
            Inner::Gd($p) => $e,
            Inner::St($p) => $e,
        }
    };
}

enum Inner {
    Gd(ports_gd::Ports),
    St(ports_st::Ports),
}
pub struct Ports(Inner, Bus, Oled);

/// The bus or the panel that was asked for last. The pointer is good for the borrow of
/// `Ports` that it was handed out with.
pub enum Bus {
    None,
    Gd(*mut ports_gd::Bus),
    St(*mut ports_st::Bus),
}
pub enum Oled {
    None,
    Gd(*mut ports_gd::Oled),
    St(*mut ports_st::Oled),
}

impl embedded_hal::i2c::ErrorType for Bus {
    type Error = embedded_hal::i2c::ErrorKind;
}
impl embedded_hal_async::i2c::I2c for Bus {
    async fn transaction(&mut self, address: u8, operations: &mut [embedded_hal::i2c::Operation<'_>]) -> Result<(), Self::Error> {
        use embedded_hal::i2c::Error;
        // SAFETY: see `Bus`.
        match self {
            Bus::Gd(b) => unsafe { &mut **b }.transaction(address, operations).await.map_err(|e| e.kind()),
            Bus::St(b) => unsafe { &mut **b }.transaction(address, operations).await.map_err(|e| e.kind()),
            Bus::None => Err(embedded_hal::i2c::ErrorKind::Other),
        }
    }
}
impl display_core::Interface for Oled {
    type Error = ();
    async fn command(&mut self, bytes: &[u8]) -> Result<(), ()> {
        // SAFETY: see `Bus`.
        match self {
            Oled::Gd(o) => unsafe { &mut **o }.command(bytes).await.map_err(drop),
            Oled::St(o) => unsafe { &mut **o }.command(bytes).await.map_err(drop),
            Oled::None => Err(()),
        }
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), ()> {
        // SAFETY: see `Bus`.
        match self {
            Oled::Gd(o) => unsafe { &mut **o }.data(bytes).await.map_err(drop),
            Oled::St(o) => unsafe { &mut **o }.data(bytes).await.map_err(drop),
            Oled::None => Err(()),
        }
    }
    async fn delay_ms(&mut self, ms: u32) {
        embassy_time::Timer::after_millis(u64::from(ms)).await;
    }
}

macro_rules! bus {
    ($name:ident) => {
        pub fn $name(&mut self) -> &mut Bus {
            self.1 = match &mut self.0 {
                Inner::Gd(p) => Bus::Gd(p.$name()),
                Inner::St(p) => Bus::St(p.$name()),
            };
            &mut self.1
        }
    };
}

impl Ports {
    bus!(storage);
    bus!(climate);
    bus!(touch);
    pub fn oled(&mut self) -> &mut Oled {
        self.2 = match &mut self.0 {
            Inner::Gd(p) => Oled::Gd(p.oled()),
            Inner::St(p) => Oled::St(p.oled()),
        };
        &mut self.2
    }
    pub fn oled_reset(&mut self, asserted: bool) {
        both!(&mut self.0, p => p.oled_reset(asserted))
    }
    pub fn rfid_reset(&mut self, high: bool) {
        both!(&mut self.0, p => p.rfid_reset(high))
    }
    pub fn uart_write(&mut self, bytes: &[u8]) {
        both!(&mut self.0, p => p.uart_write(bytes))
    }
    pub fn uart_read(&mut self) -> Option<u8> {
        both!(&mut self.0, p => p.uart_read())
    }
    pub fn pm_read(&mut self) -> Option<u8> {
        both!(&mut self.0, p => p.pm_read())
    }
    pub fn pm_write(&mut self, bytes: &[u8; 4]) {
        both!(&mut self.0, p => p.pm_write(bytes))
    }
    pub fn gesture_read(&mut self) -> Option<u8> {
        both!(&mut self.0, p => p.gesture_read())
    }
    pub fn interlocks(&self) -> u8 {
        both!(&self.0, p => p.interlocks())
    }
    pub fn buttons(&self) -> u8 {
        both!(&self.0, p => p.buttons())
    }
    pub fn rail(&mut self, rail: bool) {
        both!(&mut self.0, p => p.rail(rail))
    }
    pub fn lights(&mut self, lamps: [u8; 5]) {
        both!(&mut self.0, p => p.lights(lamps))
    }
    pub fn sensor(&mut self, on: bool) {
        both!(&mut self.0, p => p.sensor(on))
    }
    pub fn motor(&mut self, supply: bool, release: bool) {
        both!(&mut self.0, p => p.motor(supply, release))
    }
    pub fn tone(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        both!(&mut self.0, p => p.tone(notes))
    }
    pub fn charge(&mut self, ionizer: bool, uv: bool) {
        both!(&mut self.0, p => p.charge(ionizer, uv))
    }
    pub fn pulses(&mut self) -> u32 {
        both!(&mut self.0, p => p.pulses())
    }
    pub fn step_done(&self) {
        both!(&self.0, p => p.step_done())
    }
    pub fn drive(&mut self, rpm: Option<Rpm>) {
        both!(&mut self.0, p => p.drive(rpm))
    }
}

pub fn init() -> Ports {
    vectors::select(st());
    let inner = if st() { Inner::St(ports_st::init()) } else { Inner::Gd(ports_gd::init()) };
    Ports(inner, Bus::None, Oled::None)
}

pub fn kind() -> Kind {
    if st() {
        return ports_st::kind();
    }
    use ports_gd::Kind as K;
    match ports_gd::kind() {
        K::Mb5 => Kind::Mb5,
        K::Vb4 => Kind::Vb4,
        K::Za1 => Kind::Za1,
        K::Meb1 => Kind::Meb1,
        K::Mb5a => Kind::Mb5a,
        K::Mb3 => Kind::Mb3,
    }
}
pub fn program(target: slot_image::product::Target) -> (u32, u32) {
    chip!(m => m::program(target))
}
pub fn unique_id() -> [u8; 12] {
    chip!(m => m::unique_id())
}
pub fn take_reset_cause() -> u8 {
    chip!(m => m::take_reset_cause())
}
pub fn signed_version() -> Option<(u16, u16, u16, u32)> {
    if st() { ports_st::signed_version() } else { None }
}
pub mod start {
    use super::st;
    pub fn note_step(step: u8) {
        chip!(m => m::start::note_step(step))
    }
    pub fn note_stop(stop: u8) {
        chip!(m => m::start::note_stop(stop))
    }
    pub fn last_note() -> (u8, u8) {
        chip!(m => m::start::last_note())
    }
    pub fn unmask() {
        chip!(m => m::start::unmask())
    }
    pub fn fault(why: u8) -> ! {
        chip!(m => m::start::fault(why))
    }
    pub fn mark_healthy() {
        chip!(m => m::start::mark_healthy())
    }
    pub fn forget_late_stops() {
        chip!(m => m::start::forget_late_stops())
    }
    pub fn feed_watchdog() {
        chip!(m => m::start::feed_watchdog())
    }
    // Only the 3H has these.
    pub fn note_latch(latched: bool) {
        ports_st::start::note_latch(latched)
    }
    pub fn was_latched() -> bool {
        ports_st::start::was_latched()
    }
}
pub mod loader {
    use super::st;
    pub fn enter() -> ! {
        chip!(m => m::loader::enter())
    }
}
pub use ports_st::receive;

/// The first stage, before RAM is initialised. Gives the stack for everything behind it, 0:
/// the one that the linker has chosen. An STM32F412 has 256 KiB: its stack goes to the end
/// of them. What builds the 3H's part needs more than the smallest board has left.
extern "C" fn prepare() -> u32 {
    chip!(m => m::start::prepare());
    if st() { 0x2004_0000 } else { 0 }
}
core::arch::global_asm!(
    ".section .text.__first,\"ax\",%progbits",
    ".global __pre_init", ".type __pre_init,%function", ".thumb_func",
    "__pre_init:", "cpsid i", "push {{r4, lr}}", "bl {prepare}", "pop {{r4, lr}}",
    "cbz r0, 1f", "msr msp, r0", "1:", "bx lr",
    ".global __early_reset", ".type __early_reset,%function", ".thumb_func",
    "__early_reset:", "cpsid i", "b.w Reset",
    ".global __early_mask", ".type __early_mask,%function", ".thumb_func",
    "__early_mask:", "cpsid i", "bx lr",
    prepare = sym prepare,
);
