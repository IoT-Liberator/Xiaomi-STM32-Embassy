// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
//! One assembly and clock for every controller. Firmware, stock binaries,
//! test stand-ins and serial co-simulation differ only in their startup inputs.
mod display;
mod i2c;
mod image;
mod particle_device;
mod stimuli;
pub mod topology;
use crate::devices::fan::Fan;
use crate::devices::switch::Switch;
use crate::devices::Touch;
use crate::devices::{
    Chime, Clrc663, CubicAnswers, Device, Ee24, Io, LedDigits, Ntag, Pms, PmsConfig, PwmOut, Sgp30,
    Sht3x, Sht4x, Ssd1320, Ssd1327, TouchKeys, UartPeer,
};
use crate::elf::{Elf, Segment};
use crate::miio::MiioHost;
use cortexsim_core::f4::rcc::{CSR_IWDGRSTF, CSR_PINRSTF, CSR_SFTRSTF};
use cortexsim_core::mcu::{Mcu, Stop};
use cortexsim_core::system::System;
pub use cortexsim_devices::Trace;
use cortexsim_devices::{record, Devices, Output};
pub use cortexsim_host::reset::AfterReset;
pub use display::Display;
use particle_device::ParticleDevice;
use std::cell::RefCell;
use std::rc::Rc;
pub use stimuli::{reference_stimuli, ProductOptions};
pub use topology::*;

/// UID of the default tag: NXP maker code, the rest synthetic.
pub const SYNTHETIC_TAG_UID: [u8; 7] = [0x04, 0x5E, 0x11, 0x7A, 0x22, 0x80, 0x01];

pub struct ProductBoard {
    pub product: &'static Product,
    pub mcu: Mcu,
    pub elf: Elf,
    pub host: MiioHost,
    /// The climate sensor, whichever the product has.
    pub sht3x: Option<Rc<RefCell<Sht3x>>>,
    pub sht4x: Option<Rc<RefCell<Sht4x>>>,
    pub gas: Option<Rc<RefCell<Sgp30>>>,
    pub ee: Rc<RefCell<Ee24>>,
    pub rfid: Option<Rc<RefCell<Clrc663>>>,
    /// The filter's tag while the filter is out (`cosim`).
    pub filter_taken_out: Option<Ntag>,
    pub touch: Option<Rc<RefCell<TouchKeys>>>,
    pub dedicated_touch: Option<Rc<RefCell<Touch>>>,
    pub gestures: Option<Rc<RefCell<UartPeer>>>,
    pub display: Display,
    pub fan: Rc<RefCell<Fan>>,
    pub pms: Rc<RefCell<Pms>>,
    particle_device: ParticleDevice,
    pub guard: Rc<RefCell<Switch>>,
    pub lid: Option<Rc<RefCell<Switch>>>,
    pub keys: Vec<Rc<RefCell<Switch>>>,
    pub buzzer: Rc<RefCell<PwmOut>>,
    /// The buzzer's notes, on the boards that strike them.
    pub chime: Option<Rc<RefCell<Chime>>>,
    pub indicators: Vec<Rc<RefCell<PwmOut>>>,
    /// Every pin/time-driven device, in the order they are served.
    pub devices: Devices,
    pub opts: ProductOptions,
    /// Where the core starts at power-on and after a reset with
    /// [`AfterReset::Boot`].
    pub start: u32,
    /// System resets: (virtual ns, cause).
    pub reset_log: Vec<(u64, &'static str)>,
    /// Bytes each UART sent (index 1..=6), with their cycle.
    pub serial: [Vec<(u64, u8)>; 7],
    pub trace: Trace,
    next_pump_ms: u64,
    host_rx: Vec<u8>,
}

/// Hand what the chip sent and drove since the last time to the devices.
fn deliver(
    sys: &System,
    link: usize,
    devices: &Devices,
    serial: &mut [Vec<(u64, u8)>; 7],
    trace: &mut Trace,
    host_rx: &mut Vec<u8>,
) {
    devices.deliver(sys, |output| {
        record(trace, serial, &output);
        if let Output::Uart { port, byte } = output {
            if port == link {
                host_rx.push(byte.byte);
            }
        }
    });
}

/// The flag of a reset request: the independent watchdog has another name on
/// the GD32.
fn cause_flag(why: &str) -> u32 {
    match why {
        "IWDG" | "FWDGT" => CSR_IWDGRSTF,
        _ => CSR_SFTRSTF,
    }
}

impl ProductBoard {
    /// Load a complete flash fixture at the processor's flash base.
    pub fn from_flash_image(
        product: &'static Product,
        flash: &[u8],
        mut opts: ProductOptions,
    ) -> Result<Self, String> {
        let start = product.chip.flash_base;
        opts.after_reset = AfterReset::Boot;
        let elf = Elf {
            entry: 0,
            segments: vec![Segment {
                paddr: start,
                data: flash.to_vec(),
            }],
            symbols: Vec::new(),
            markers: Vec::new(),
        };
        Self::build(product, elf, start, opts)
    }

    /// Update the particle concentration without changing the stream schedule.
    pub fn set_pm25(&self, value: u16) {
        self.pms.borrow_mut().pm25 = value;
    }

    pub fn clock(&self) -> u32 {
        self.fan.borrow().clock_hz()
    }

    pub fn now_us(&self) -> u64 {
        self.now_ps() / 1_000_000
    }
    pub fn set_dedicated_touch(&mut self, touched: bool) {
        self.dedicated_touch
            .as_ref()
            .expect("single touch pad")
            .borrow_mut()
            .set_at(self.now_ps(), touched);
    }
    pub fn ssd1327(&self) -> &Rc<RefCell<Ssd1327>> {
        let Display::Ssd1327(panel) = &self.display else {
            panic!("expected SSD1327")
        };
        panel
    }

    /// Block or free the fan rotor now.
    pub fn set_stalled(&mut self, stalled: bool) {
        let t = self.now_ps();
        self.fan.borrow_mut().set_stalled(t, stalled);
    }
    /// Inject `n` noise pulses on FG now.
    pub fn pulse_fg(&mut self, n: u32) {
        let t = self.now_ps();
        self.fan.borrow_mut().pulse_fg(t, n);
    }

    /// Drop what the MCU sent on the MIIO line that the host has not read
    /// yet.
    pub fn host_skip(&mut self) {
        self.host_rx.clear();
        self.host.carry.clear();
    }

    /// An application ELF, started from its vector table.
    pub fn new(
        product: &'static Product,
        elf_bytes: &[u8],
        opts: ProductOptions,
    ) -> Result<Self, String> {
        Self::build(product, Elf::parse(elf_bytes)?, product.vectors, opts)
    }

    /// The bare program, placed where the loader puts it. No symbols.
    pub fn from_payload(
        product: &'static Product,
        program: &[u8],
        opts: ProductOptions,
    ) -> Result<Self, String> {
        let elf = Elf {
            entry: 0,
            segments: vec![Segment {
                paddr: product.load,
                data: program.to_vec(),
            }],
            symbols: Vec::new(),
            markers: Vec::new(),
        };
        Self::build(product, elf, product.vectors, opts)
    }

    /// The program of a transfer file, once its checksums hold.
    pub fn from_transfer(
        product: &'static Product,
        file: &[u8],
        opts: ProductOptions,
    ) -> Result<Self, String> {
        Self::from_payload(product, product.payload(file)?, opts)
    }

    /// An image put together by the caller, started from the vector table
    /// at `start`.
    pub fn from_image(
        product: &'static Product,
        elf: Elf,
        start: u32,
        opts: ProductOptions,
    ) -> Result<Self, String> {
        Self::build(product, elf, start, opts)
    }

    fn build(
        p: &'static Product,
        elf: Elf,
        start: u32,
        opts: ProductOptions,
    ) -> Result<Self, String> {
        let mut mcu = image::load(p, &elf, &opts)?;
        let sys = mcu.sys.clone();
        let hub = &sys.p.f4;
        let i2c::Peripherals {
            ee,
            rfid,
            sht3x,
            sht4x,
            gas,
            dedicated_touch,
            touch,
        } = i2c::attach(p, &sys, &opts)?;
        let display = Display::attach(p, &sys)?;
        let fan = Rc::new(RefCell::new(Fan::new(
            opts.fan,
            p.pulses_per_rev,
            p.fan_clock,
            p.fan_fg,
            p.fan_brake,
        )));
        let switch = |pin: Pin, high: bool| Rc::new(RefCell::new(Switch::new(pin.0, pin.1, high)));
        let contacts = p.contact_levels();
        let guard = switch(p.guard, contacts.door.is_open(true));
        let lid = match (p.lid, contacts.lid) {
            (Some(pin), Some(level)) => Some(switch(pin, level.is_open(true))),
            (None, None) => None,
            _ => return Err("upper lid route and open level disagree".into()),
        };
        let keys: Vec<_> = p
            .keys
            .iter()
            .map(|&(pin, high)| switch(pin, high))
            .collect();
        // At rest: closed, released, no touch, tach low.
        {
            let io = Io::new(&sys);
            for s in [&guard].into_iter().chain(&lid).chain(&keys) {
                s.borrow_mut().apply(&io, false);
                s.borrow_mut().changes = 0;
            }
            if let Some(t) = p.touch_device.map(TouchDevice::interrupt) {
                io.drive(t.0, t.1, Some(touch.is_some()));
            }
            io.drive(p.fan_fg.0, p.fan_fg.1, Some(false));
            for &(pin, level) in p.held {
                io.drive(pin.0, pin.1, Some(level));
            }
        }
        hub.pin_events.borrow_mut().clear();

        let set = if opts.pms_control {
            p.particle_control
        } else {
            NONE
        };
        let pms = Rc::new(RefCell::new(Pms::new(
            p.particles,
            p.uart_base(p.particles),
            set,
            PmsConfig {
                header: opts.header,
                pm25: 86,
                cubic: CubicAnswers {
                    version: b"PM V3.01.1.01".to_vec(),
                    serial: vec![0, 0, 0, 1, 0, 2, 0, 3, 0, 4],
                    calibration: vec![115],
                },
                ..PmsConfig::default()
            },
        )));
        {
            let mut s = pms.borrow_mut();
            s.period_ms = opts.pms_period_ms;
            if set != NONE && opts.initially_asleep {
                s.start_asleep();
            }
        }
        let gestures = p.gestures.map(|port| {
            let u = usize::from(port.instance);
            Rc::new(RefCell::new(UartPeer::new(
                u,
                p.uart_base(u),
                port.device.baud,
            )))
        });
        let output = |pin: Pin| Rc::new(RefCell::new(PwmOut::new(pin.0, pin.1)));
        let buzzer = output(p.buzzer);
        let chime =
            (p.strike != NONE).then(|| Rc::new(RefCell::new(Chime::new(p.buzzer, p.strike))));
        let indicators: Vec<_> = p.indicators.iter().map(|&i| output(i)).collect();

        let mut devices: Vec<Rc<RefCell<dyn Device>>> = vec![fan.clone(), guard.clone()];
        devices.extend(lid.iter().chain(&keys).map(|s| s.clone() as _));
        let particle_device = ParticleDevice::new(pms.clone());
        devices.push(Rc::new(RefCell::new(particle_device.clone())));
        match &display {
            Display::Ssd1327(d) => devices.push(d.clone()),
            Display::Ssd1320(d) => devices.push(d.clone()),
            Display::Digits(d) => devices.push(d.clone()),
            Display::None => {}
        }
        devices.extend(dedicated_touch.iter().map(|d| d.clone() as _));
        devices.extend(touch.iter().map(|d| d.clone() as _));
        devices.extend(gestures.iter().map(|d| d.clone() as _));
        devices.push(buzzer.clone());
        devices.extend(chime.iter().map(|d| d.clone() as _));
        devices.extend(indicators.iter().map(|d| d.clone() as _));

        mcu.start_at_vector_table(start);
        let mut host = MiioHost::new();
        host.bare_country = opts.host_bare_country;
        Ok(ProductBoard {
            product: p,
            mcu,
            elf,
            host,
            sht3x,
            sht4x,
            gas,
            ee,
            rfid,
            filter_taken_out: None,
            touch,
            dedicated_touch,
            gestures,
            display,
            fan,
            pms,
            particle_device,
            guard,
            lid,
            keys,
            buzzer,
            chime,
            indicators,
            devices: devices.into(),
            start,
            reset_log: Vec::new(),
            serial: Default::default(),
            trace: Trace::new(),
            next_pump_ms: opts.host_step_ms,
            opts,
            host_rx: Vec::new(),
        })
    }

    pub fn now_ms(&self) -> u64 {
        self.mcu.ns() / 1_000_000
    }
    /// Virtual time now (ps).
    pub fn now_ps(&self) -> u64 {
        self.mcu.sys.p.f4.ps(self.mcu.now())
    }

    /// Open (true) or close the filter door.
    pub fn set_guard(&mut self, open: bool) {
        self.guard.borrow_mut().set_at(self.now_ps(), open);
    }
    /// Open (true) or close the upper lid (4 and 4 Pro).
    pub fn set_lid(&mut self, open: bool) {
        self.lid
            .as_ref()
            .expect("a board with a lid contact")
            .borrow_mut()
            .set_at(self.now_ps(), open);
    }
    /// Press (true) or release key `id` (not on the Elite: `set_touch`).
    pub fn set_key(&mut self, id: usize, pressed: bool) {
        self.keys[id].borrow_mut().set_at(self.now_ps(), pressed);
    }
    /// The touched keys of the Elite, a bit each.
    pub fn set_touch(&mut self, keys: u8) {
        self.touch
            .as_ref()
            .expect("a board with touch keys")
            .borrow_mut()
            .set_at(self.now_ps(), keys);
    }
    /// A gesture packet of the Smartmi's sensor.
    pub fn gesture(&mut self, packet: &[u8]) {
        self.gestures
            .as_ref()
            .expect("a board with a gesture sensor")
            .borrow_mut()
            .send(self.now_ps(), packet);
    }
    /// Substitute the sensor at its existing event-delivery position.
    pub fn replace_particle_device(&mut self, device: Rc<RefCell<dyn Device>>) {
        self.particle_device.replace(device);
    }

    /// One particle frame now, whatever the sensor's own schedule.
    pub fn send_particles(&mut self) {
        let t = self.now_ps();
        let mut s = self.pms.borrow_mut();
        let f = s.frame();
        s.send(t, &f);
    }

    fn reset(&mut self, flags: u32, why: &'static str) {
        let boot = (self.opts.after_reset == AfterReset::Boot).then_some(self.start);
        self.mcu.system_reset(flags, boot);
        self.reset_log.push((self.mcu.ns(), why));
    }
    /// A reset from the NRST pin.
    pub fn pin_reset(&mut self) {
        self.reset(CSR_PINRSTF, "NRST");
    }

    /// Run `ms` of virtual time with the host answering every step.
    pub fn run_ms(&mut self, ms: u64) -> Stop {
        self.run_until_ns(self.mcu.ns() + ms * 1_000_000)
    }

    /// Run until virtual time reaches `target_ns` (or a stop).
    pub fn run_until_ns(&mut self, target_ns: u64) -> Stop {
        let step = self.opts.host_step_ms;
        let link = self.product.miio;
        let link_base = self.product.uart_base(link);
        let stop = loop {
            // The clock tree can change while running: aim at the target
            // time under the current clocks and go again until reached.
            let until = self.mcu.cycle_at_ns(target_ns);
            let mut hook = |sys: &System, now: u64| -> Result<Option<u64>, ()> {
                deliver(
                    sys,
                    link,
                    &self.devices,
                    &mut self.serial,
                    &mut self.trace,
                    &mut self.host_rx,
                );
                let hub = &sys.p.f4;
                let now_ps = hub.ps(now);
                let ms_now = now_ps / 1_000_000_000;
                let mut wish = self.devices.act(sys, now_ps);
                if step != 0 {
                    if ms_now >= self.next_pump_ms {
                        let reply = self.host.pump(ms_now, &std::mem::take(&mut self.host_rx));
                        if !reply.is_empty() {
                            hub.uart_rx.borrow_mut()[link].extend(reply);
                            sys.p.rx_byte(sys, link_base, 0);
                        }
                        self.next_pump_ms = ms_now - ms_now % step + step;
                    }
                    let t = self.next_pump_ms * 1_000_000_000;
                    wish = Some(wish.map_or(t, |w| w.min(t)));
                }
                Ok(wish.map(|t| hub.clocks.borrow().cycle_at_ps(u128::from(t)).max(now + 1)))
            };
            let st = self.mcu.run_until(until, &mut hook);
            if let Stop::ResetRequest(why) = st {
                // An internal reset also drives NRST low.
                let cause = cause_flag(why);
                self.reset(cause | CSR_PINRSTF, why);
                continue;
            }
            if st != Stop::Reached || self.mcu.ns() >= target_ns {
                break st;
            }
        };
        let sys = self.mcu.sys.clone();
        deliver(
            &sys,
            link,
            &self.devices,
            &mut self.serial,
            &mut self.trace,
            &mut self.host_rx,
        );
        stop
    }

    /// Name an address from the firmware's symbols.
    pub fn describe(&self, addr: u32) -> String {
        match self.elf.symbolize(addr) {
            Some((n, off)) => format!("{addr:#010x} <{n}+{off:#x}>"),
            None => format!("{addr:#010x}"),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod host_stimuli {
    use super::*;

    #[test]
    fn country_reply_format_is_selected_by_stimuli() {
        for p in [&MB4, &MB4A] {
            for bare in [false, true] {
                let mut payload = Vec::new();
                payload.extend(0x2000_1000u32.to_le_bytes());
                payload.extend((p.vectors + 9).to_le_bytes());
                payload.extend(0xe7feu16.to_le_bytes());
                let options = ProductOptions {
                    host_bare_country: bare,
                    ..ProductOptions::default()
                };
                let mut board = ProductBoard::from_payload(p, &payload, options).unwrap();
                board.host.country = Some("EU".into());
                let expected: &[u8] = if bare { b"EU\r" } else { b"country_code EU\r" };
                assert_eq!(board.host.pump(0, b"country_code\r"), expected, "{}", p.id);
            }
        }
        assert!(!reference_stimuli(&MB4).host_bare_country);
        assert!(reference_stimuli(&MB4A).host_bare_country);
    }
}
