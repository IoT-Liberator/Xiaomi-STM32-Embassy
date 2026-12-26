mod bus;
mod buzzer;
#[cfg(not(feature = "za1"))]
mod charge;
pub(crate) mod clocks;
mod deadline;
pub use deadline::start_motor_executor;
mod fan;
mod idle;
mod interrupts;
mod io;
mod light;
#[cfg(not(feature = "meb1"))]
pub mod loader;
#[cfg(feature = "meb1")]
pub mod receive;
pub mod start;

use embassy_stm32 as hal;
use embassy_stm32::{
    exti::{
        ExtiInput,
        TriggerEdge::{Falling, Rising},
    },
    gpio::{Input, Level, Output, OutputType, Pull, Speed},
    i2c::I2c,
    mode::Blocking,
    spi::Spi,
    time::Hertz,
    timer::{
        low_level::CountingMode,
        simple_pwm::{PwmPin, PwmPinConfig, SimplePwm},
    },
};
use embedded_io::Write;
use purifier_core::{Drive, profile::Rpm};

use crate::Oled;
pub use bus::Bus;
pub use fan::emergency_stop;
use interrupts::{EVENTS, UartIrqs};
use io::{Serial, i2c_config, serial_config, spi_config};

type Line = ExtiInput<'static, Blocking>;
/// Longer than the longest line takes at 115200 Bd.
const LINE_TIME: embassy_time::Duration = embassy_time::Duration::from_millis(60);

/// Resources for one purifier. No GD32 peripheral requiring clock adaptation
/// can be reconfigured outside this crate.
pub struct Ports {
    /// OLED transfer interface. Reset remains a separate GPIO operation.
    oled: Option<Oled>,
    motor: Option<Motor>,
    oled_rst: Output<'static>,
    rfid_rst: Output<'static>,
    miio: Serial,
    pm_rx: Option<embassy_stm32::usart::BufferedUartRx<'static>>,
    // Dropping TX floats its GPIO even on boards which only listen.
    _pm_tx: embassy_stm32::usart::BufferedUartTx<'static>,
    #[cfg(feature = "za1")]
    gestures: Serial,
    storage: Bus,
    #[cfg(any(feature = "meb1", feature = "za1"))]
    climate: Bus,
    /// Sensor supply, motor output and, on the 4 Pro, the buzzer's.
    sensor: Output<'static>,
    #[cfg(feature = "vb4")]
    buzzer: Output<'static>,
    light: light::Light,
    _reserved: idle::Reserved,
    key: Line,
    other_keys: [Option<Input<'static>>; 2],
}

/// Interrupt-task ownership of the drive, its safety inputs and its deadline.
pub struct Motor {
    fan: fan::Motor,
    deadline: crate::sup_tick::SupTick,
    #[cfg(not(feature = "za1"))]
    rail: Output<'static>,
    #[cfg(feature = "meb1")]
    release: Output<'static>,
    _tach: Line,
    contact: Line,
    lid: Option<Line>,
}

impl Motor {
    /// Arm or refresh only after a complete supervisor step.
    pub fn feed(&mut self) {
        if self.deadline.feed().is_err() {
            deadline::missed();
        }
    }

    /// Wait for the next supervisor compare event.
    pub async fn wait(&mut self) {
        deadline::TICK.wait().await;
    }

    /// Active-high open contacts (primary: bit 0, upper lid: bit 1).
    /// Includes short opening pulses since the previous read.
    pub fn interlocks(&self) -> u8 {
        EVENTS.contacts(
            self.contact.is_high(),
            self.lid.as_ref().is_some_and(Line::is_high),
        )
    }

    /// Outputs of the 4 and 4 Pro beside the fan. The motor output goes low
    /// only behind the fan's own stop.
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    pub fn rail(&mut self, rail: bool) {
        self.rail.set_level(Level::from(rail));
    }

    /// Supply and release of the motor. The clock comes later and goes first.
    #[cfg(feature = "meb1")]
    pub fn motor(&mut self, supply: bool, release: bool) {
        self.rail.set_level(Level::from(supply));
        self.release.set_level(Level::from(release));
    }

    /// Ionizer, or plasma and UV on Elite. An open contact, also one that was
    /// open since the last pass, keeps them off here too.
    #[cfg(not(feature = "za1"))]
    pub fn charge(&mut self, ionizer: bool, uv: bool) {
        critical_section::with(|_| {
            let closed = !self.inhibited();
            charge::set(ionizer && closed, uv && closed);
        });
    }

    fn inhibited(&self) -> bool {
        EVENTS.inhibited() || self.contact.is_high() || self.lid.as_ref().is_some_and(Line::is_high)
    }

    /// Wrapping total of falling feedback edges, 15 per revolution.
    pub fn pulses(&mut self) -> u32 {
        EVENTS.pulses()
    }

    /// Return the actual drive after the final contact and divider checks.
    /// The EXTI stop and the task must not interleave register writes.
    // Keep this boundary callable from the linked ELF register probe.
    #[inline(never)]
    pub fn drive(&mut self, rpm: Option<Rpm>) -> Drive<Rpm> {
        critical_section::with(|_| {
            let request = if self.inhibited() {
                Drive::Stop
            } else {
                rpm.map_or(Drive::Stop, Drive::Run)
            };
            self.fan.apply(request)
        })
    }
}

impl Ports {
    /// Transfer the motor and its pins to the supervisor once.
    pub fn take_motor(&mut self) -> Motor {
        self.motor.take().expect("motor already claimed")
    }

    /// Transfer the SPI bus and display control lines to the display task once.
    pub fn take_oled(&mut self) -> Oled {
        self.oled.take().expect("display already claimed")
    }

    /// EEPROM and RFID bus.
    pub fn storage(&mut self) -> &mut Bus {
        &mut self.storage
    }

    /// Climate sensor bus, shared with storage on 4 and 4 Pro.
    pub fn climate(&mut self) -> &mut Bus {
        #[cfg(any(feature = "meb1", feature = "za1"))]
        {
            &mut self.climate
        }
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        {
            &mut self.storage
        }
    }

    /// OLED reset is active low.
    pub fn oled_reset(&mut self, asserted: bool) {
        self.oled_rst.set_level(Level::from(!asserted));
    }

    /// Raw reset level. RFID controller variants differ in polarity.
    pub fn rfid_reset(&mut self, high: bool) {
        self.rfid_rst.set_level(Level::from(high));
    }

    /// Enqueue a complete MIIO transmission. The UART interrupt drains it.
    pub fn uart_write(&mut self, bytes: &[u8]) {
        // The buffer holds a whole line. With the last one gone the write cannot
        // wait. A line for which there is no room in time is left out whole.
        let start = embassy_time::Instant::now();
        while !io::sent() {
            if start.elapsed() > LINE_TIME {
                io::send();
                return;
            }
        }
        self.miio.write_all(bytes).expect("MIIO transmit");
        // The driver starts its interrupt only for an empty buffer, as it was
        // before the copy. Bytes left behind by that race go out now.
        io::send();
    }

    /// Take one buffered MIIO byte without waiting.
    pub fn uart_read(&mut self) -> Option<u8> {
        io::byte(&mut self.miio)
    }

    /// Hand the sensor RX ring to its receiver task. The control task retains TX.
    pub fn take_particle_rx(&mut self) -> embassy_stm32::usart::BufferedUartRx<'static> {
        self.pm_rx
            .take()
            .expect("particle receiver already claimed")
    }

    /// Send a question to the particle sensor. One is out at a time and fits the
    /// buffer, so this does not wait.
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    pub fn pm_write(&mut self, bytes: &[u8; 4]) {
        let _ = self._pm_tx.write_all(bytes);
    }

    /// Take one gesture byte on Smartmi. Other products have no such port.
    pub fn gesture_read(&mut self) -> Option<u8> {
        #[cfg(feature = "za1")]
        {
            io::byte(&mut self.gestures)
        }
        #[cfg(not(feature = "za1"))]
        {
            None
        }
    }

    /// Active buttons in product ID order. On Elite bit 0 means the
    /// active-low touch interrupt, read the contacts via the climate bus.
    pub fn buttons(&self) -> u8 {
        EVENTS.keys([
            self.key.is_high() == cfg!(feature = "za1"),
            self.other_keys[0].as_ref().is_some_and(Input::is_low),
            self.other_keys[1].as_ref().is_some_and(Input::is_low),
        ])
    }

    /// Lights beside the display, percent of each channel.
    pub fn lights(&mut self, lamps: [u8; light::LAMPS]) {
        self.light.show(lamps);
    }

    /// The particle sensor runs while its line is high.
    pub fn sensor(&mut self, on: bool) {
        self.sensor.set_level(Level::from(on));
    }

    /// Start a tone.
    pub fn tone(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        // It stays high from the first tone on, silent or not.
        #[cfg(feature = "vb4")]
        self.buzzer.set_high();
        buzzer::play(notes);
    }
}

/// Why the controller started, in the numbers of the original firmware: 0 power
/// or the reset pin, 1 software, 3 a watchdog. Call it once per start.
#[must_use]
pub fn take_reset_cause() -> u8 {
    const POWER: u32 = 1 << 27;
    const SOFTWARE: u32 = 1 << 28;
    const WATCHDOG: u32 = 3 << 29;
    let flags = start::reset_flags();
    if flags & WATCHDOG != 0 {
        3
    } else if flags & POWER == 0 && flags & SOFTWARE != 0 {
        1
    } else {
        0
    }
}

/// The unique ID of the controller, in address order.
#[must_use]
pub fn unique_id() -> [u8; 12] {
    const AT: usize = if cfg!(feature = "meb1") {
        0x1FFF_7A10
    } else {
        0x1FFF_F7E8
    };
    // SAFETY: twelve bytes of read-only system memory from AT.
    core::array::from_fn(|i| unsafe { core::ptr::read_volatile((AT as *const u8).add(i)) })
}

/// Length and CRC-32 of the running application, as its transfer file has them:
/// the program with its padding, without the file's own checksums.
#[must_use]
pub fn program(target: slot_image::product::Target) -> (u32, u32) {
    unsafe extern "C" {
        static __sidata: u32;
        static __sdata: u32;
        static __edata: u32;
    }
    let at = |symbol: *const u32| symbol as usize;
    let used = at(&raw const __sidata)
        .wrapping_add(at(&raw const __edata))
        .wrapping_sub(at(&raw const __sdata))
        .wrapping_sub(target.base() as usize);
    let len = target.program_len(used);
    // SAFETY: flash from the application's base to the end of its region, which
    // nothing writes while it runs.
    let bytes = unsafe { core::slice::from_raw_parts(target.base() as *const u8, len) };
    let mut crc = slot_image::Crc::new();
    crc.update(bytes);
    (len as u32, crc.finish())
}

/// Claim pins, set clocks and start with the fan command disabled.
/// Call once, before scheduling any timer or using a bus.
// Retain the initialization boundary in optimized builds.
#[inline(never)]
pub fn init() -> Ports {
    let p = clocks::take();
    use Level::{High, Low};
    use idle::{af, latch};
    // Initial levels. UV, plasma and ionizer start low.
    #[cfg(feature = "meb1")]
    let reserved = [
        af(p.PA11, 8),
        af(p.PA12, 8), // USART6
        af(p.PA7, 9),  // TIM14 tone
        af(p.PA9, 1),
        af(p.PA15, 1),
        af(p.PB10, 1),
        af(p.PC7, 3),
        af(p.PC8, 3),
        latch(p.PA1, Low),
        latch(p.PB1, High),
        latch(p.PC10, High),
        latch(p.PC13, High),
        latch(p.PC14, High),
        latch(p.PB3, Low),  // UV
        latch(p.PC11, Low), // Plasma
    ];
    #[cfg(feature = "mb5")]
    let reserved = [
        af(p.PA2),
        idle::rx(p.PA3), // USART2
        af(p.PA6),
        af(p.PA7),
        af(p.PB0),
        af(p.PC8), // TIM3, TIM8
        latch(p.PA5, High),
        latch(p.PA11, High),
        latch(p.PC7, High),
        latch(p.PC13, Low),
    ];
    #[cfg(feature = "vb4")]
    let reserved = [
        af(p.PC12),
        idle::rx(p.PD2), // UART5
        af(p.PA9),
        af(p.PA10),
        af(p.PA11),
        af(p.PC9), // TIM1, TIM8
        latch(p.PA15, High),
        latch(p.PC8, High),
        latch(p.PB4, High),
        latch(p.PC13, Low),
    ];
    #[cfg(feature = "za1")]
    let reserved = [
        af(p.PA6),
        af(p.PA7),
        af(p.PB0),
        af(p.PB1),
        af(p.PC8), // TIM3, TIM8
        latch(p.PC2, High),
        latch(p.PC12, High),
    ];
    #[cfg(feature = "mb5")]
    let (sensor, rail) = (p.PA15, p.PC3);
    #[cfg(feature = "vb4")]
    let (sensor, rail) = (p.PA1, p.PB5);
    #[cfg(feature = "meb1")]
    let sensor = p.PA0;
    #[cfg(feature = "za1")]
    let sensor = p.PA15;
    let sensor = Output::new(sensor, Low, Speed::Low);
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    let rail = Output::new(rail, High, Speed::Low);
    #[cfg(feature = "meb1")]
    let (rail, release) = (
        Output::new(p.PD2, Low, Speed::Low),
        Output::new(p.PC0, High, Speed::Low),
    );
    #[cfg(feature = "vb4")]
    let buzzer = Output::new(p.PB14, Low, Speed::Low);
    let pwm_pin = PwmPinConfig {
        #[cfg(feature = "meb1")]
        pull: Pull::None,
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    let mode = CountingMode::EdgeAlignedUp;
    #[cfg(feature = "meb1")]
    let pwm = SimplePwm::new(
        p.TIM3,
        None,
        Some(PwmPin::new_with_config(p.PB5, pwm_pin)),
        None,
        None,
        Hertz(225),
        mode,
    );
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let pwm = SimplePwm::new::<hal::gpio::AfioRemap<0>>(
        p.TIM2,
        None,
        Some(PwmPin::new_with_config(p.PA1, pwm_pin)),
        None,
        None,
        Hertz(225),
        mode,
    );
    #[cfg(feature = "vb4")]
    let pwm = SimplePwm::new::<hal::gpio::AfioRemapBool<false>>(
        p.TIM4,
        None,
        None,
        Some(PwmPin::new_with_config(p.PB8, pwm_pin)),
        None,
        Hertz(225),
        mode,
    );
    let fan = fan::new(pwm);

    #[cfg(feature = "meb1")]
    let tach = Line::new_blocking(p.PB4, p.EXTI4, Pull::None, Falling);
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let tach = Line::new_blocking(p.PA0, p.EXTI0, Pull::None, Falling);
    #[cfg(feature = "vb4")]
    let tach = Line::new_blocking(p.PB9, p.EXTI9, Pull::None, Falling);

    // Latch the opening edge only. The supervisor samples the current
    // level independently so a closing edge never counts as a new opening.
    #[cfg(feature = "meb1")]
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PA5, p.EXTI5, Pull::Up, Rising),
        None,
        Line::new_blocking(p.PA10, p.EXTI10, Pull::None, Falling),
        [None, None],
    );
    #[cfg(feature = "mb5")]
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PB4, p.EXTI4, Pull::Up, Rising),
        Some(Line::new_blocking(p.PD2, p.EXTI2, Pull::Up, Rising)),
        Line::new_blocking(p.PB10, p.EXTI10, Pull::Up, Falling),
        [
            Some(Input::new(p.PB11, Pull::Up)),
            Some(Input::new(p.PC12, Pull::Up)),
        ],
    );
    #[cfg(feature = "vb4")]
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PC4, p.EXTI4, Pull::Up, Rising),
        Some(Line::new_blocking(p.PA5, p.EXTI5, Pull::Up, Rising)),
        Line::new_blocking(p.PB7, p.EXTI7, Pull::Up, Falling),
        [
            Some(Input::new(p.PB6, Pull::Up)),
            Some(Input::new(p.PB0, Pull::Up)),
        ],
    );
    #[cfg(feature = "za1")]
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PB4, p.EXTI4, Pull::None, Rising),
        None,
        Line::new_blocking(p.PC7, p.EXTI7, Pull::None, Rising),
        [Some(Input::new(p.PC15, Pull::None)), None],
    );

    #[cfg(feature = "meb1")]
    let storage = I2c::new_blocking(p.I2C1, p.PB8, p.PB9, i2c_config(400_000));
    #[cfg(feature = "meb1")]
    let climate = I2c::new_blocking(p.I2C3, p.PA8, p.PC9, i2c_config(100_000));
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let storage = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, i2c_config(100_000));
    #[cfg(feature = "vb4")]
    let storage = I2c::new_blocking(p.I2C2, p.PB10, p.PB11, i2c_config(100_000));
    #[cfg(feature = "za1")]
    let climate = I2c::new_blocking(p.I2C2, p.PB10, p.PB11, i2c_config(100_000));
    io::mask_blocking_i2c_irqs();

    #[cfg(feature = "meb1")]
    let (dc, rst, rfid) = (p.PC6, p.PB14, p.PC12);
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let (dc, rst, rfid) = (p.PB14, p.PC6, p.PB8);
    #[cfg(feature = "vb4")]
    let (dc, rst, rfid) = (p.PC6, p.PC7, p.PB2);
    let oled_rst = Output::new(rst, Level::Low, Speed::Low);
    let rfid_rst = Output::new(rfid, Level::Low, Speed::Low);
    let oled = Oled {
        cs: Output::new(p.PB12, Level::High, Speed::Low),
        dc: Output::new(dc, Level::Low, Speed::Low),
        spi: Spi::new_txonly(
            p.SPI2,
            p.PB13,
            p.PB15,
            #[cfg(feature = "meb1")]
            p.DMA1_CH4,
            #[cfg(not(feature = "meb1"))]
            p.DMA1_CH5,
            interrupts::DisplayIrq,
            spi_config(),
        ),
    };

    let (mi_tx, mi_rx) = cortex_m::singleton!(: ([u8;512],[u8;512]) = ([0;512],[0;512])).unwrap();
    let (pm_tx, pm_rx) = cortex_m::singleton!(: ([u8;8],[u8;128]) = ([0;8],[0;128])).unwrap();
    #[cfg(feature = "meb1")]
    let (mi, rx, tx) = (p.USART1, p.PB7, p.PB6);
    #[cfg(feature = "mb5")]
    let (mi, rx, tx) = (p.USART1, p.PA10, p.PA9);
    #[cfg(feature = "vb4")]
    let (mi, rx, tx) = (p.UART4, p.PC11, p.PC10);
    #[cfg(feature = "za1")]
    let (mi, rx, tx) = (p.USART2, p.PA3, p.PA2);
    let miio = Serial::new(mi, rx, tx, mi_tx, mi_rx, UartIrqs, serial_config(115_200)).unwrap();
    #[cfg(any(feature = "meb1", feature = "vb4"))]
    let (pm, rx, tx) = (p.USART2, p.PA3, p.PA2);
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let (pm, rx, tx) = (p.UART4, p.PC11, p.PC10);
    let pm = Serial::new(pm, rx, tx, pm_tx, pm_rx, UartIrqs, serial_config(9600)).unwrap();
    #[cfg(feature = "za1")]
    let gestures = {
        let (gtx, grx) = cortex_m::singleton!(: ([u8;8],[u8;64]) = ([0;8],[0;64])).unwrap();
        Serial::new(
            p.USART1,
            p.PA10,
            p.PA9,
            gtx,
            grx,
            UartIrqs,
            serial_config(9600),
        )
        .unwrap()
    };

    #[cfg(any(feature = "vb4", feature = "za1"))]
    io::retime();
    io::finish_pins();
    // Their clocks are final now.
    use hal::pac;
    #[cfg(feature = "meb1")]
    let (storage, climate) = (
        bus::new(storage, pac::I2C1, (pac::GPIOB, 8), (pac::GPIOB, 9)),
        bus::new(climate, pac::I2C3, (pac::GPIOA, 8), (pac::GPIOC, 9)),
    );
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let storage = bus::new(storage, pac::I2C1, (pac::GPIOB, 6), (pac::GPIOB, 7));
    #[cfg(feature = "vb4")]
    let storage = bus::new(storage, pac::I2C2, (pac::GPIOB, 10), (pac::GPIOB, 11));
    #[cfg(feature = "za1")]
    let climate = bus::new(climate, pac::I2C2, (pac::GPIOB, 10), (pac::GPIOB, 11));
    buzzer::init();

    let (pm_tx, pm_rx) = pm.split();
    Ports {
        oled: Some(oled),
        motor: Some(Motor {
            fan,
            #[cfg(feature = "vb4")]
            deadline: crate::sup_tick::SupTick::new(p.TIM3),
            #[cfg(not(feature = "vb4"))]
            deadline: crate::sup_tick::SupTick::new(p.TIM4),
            #[cfg(not(feature = "za1"))]
            rail,
            #[cfg(feature = "meb1")]
            release,
            _tach: tach,
            contact,
            lid,
        }),
        oled_rst,
        rfid_rst,
        miio,
        pm_rx: Some(pm_rx),
        _pm_tx: pm_tx,
        #[cfg(feature = "za1")]
        gestures,
        storage,
        #[cfg(any(feature = "meb1", feature = "za1"))]
        climate,
        sensor,
        #[cfg(feature = "vb4")]
        buzzer,
        light: light::Light::new(),
        _reserved: reserved,
        key,
        other_keys,
    }
}
