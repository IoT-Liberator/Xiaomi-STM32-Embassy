//! Independent pin, clock, interrupt and speed expectations from the board pin maps.
//! Nominal speeds in Auto, Sleep, Favorite and Manual order intentionally repeat.
use cortexsim_core::chip::{ChipDesc, Family, GD32F303RC, GD32F303RE, STM32F412RE};

pub const T2: u32 = 0x40000000;
pub const T3: u32 = 0x40000400;
pub const T4: u32 = 0x40000800;
pub const T5: u32 = 0x40000c00;
pub const I1: u32 = 0x40005400;
pub const I2: u32 = 0x40005800;
pub const I3: u32 = 0x40005c00;
pub const F4_U1: u32 = 0x40011000;
pub const F4_U6: u32 = 0x40011400;
pub const U1: u32 = 0x40013800;
pub const U2: u32 = 0x40004400;
pub const U4: u32 = 0x40004c00;

#[derive(Debug, PartialEq, Eq)]
pub enum PinMode {
    // F1 CNF:MODE, four bits per pin.
    Nibble(u32),
    // F4 function, pull, speed and output type.
    Input(u32, u32, u32),
    Output(u32, u32, u32),
    Alternate(u32, u32, u32, u32),
}
use PinMode::*;

pub struct Fan {
    pub timer: u32,
    pub channel: u32,
    pub prescaler: u32,
    pub trigger: u32,
    pub ticks: fn(u32) -> u32,
    pub active_low: bool,
    pub rising_feedback: bool,
    pub subtract_compare: bool,
}

// A full-width period can be rounded to the closest timer tick.
fn rounded_ticks(rpm: u32) -> u32 {
    let hz = rpm / 4;
    (firmware_scenarios::clock_trial::selected().mhz * 1_000_000 + hz / 2) / hz
}
fn direct_ticks(rpm: u32) -> u32 {
    4_000_000 / rpm
}
fn truncated_ticks(rpm: u32) -> u32 {
    1_000_000 / (rpm / 4)
}
fn slow_ticks(rpm: u32) -> u32 {
    125_000 / (rpm / 4)
}

pub struct Profile {
    pub id: &'static str,
    pub chip: &'static ChipDesc,
    pub vectors: u32,
    pub early_vectors: Option<u32>,
    pub pins: &'static [(PinMode, &'static str)],
    pub pin_count: usize,
    pub high: &'static str,
    pub inactive: &'static str,
    pub exticr: [u32; 3],
    // Feedback, primary contact, optional lid, key.
    pub lines: (u32, u32, Option<u32>, u32),
    pub key_rising: bool,
    pub polled_keys: &'static [&'static str],
    // Indicator timer base and expected carrier in Hz.
    pub indicator_hz: &'static [(u32, u32)],
    pub cfgr: u32,
    pub pllcfgr: u32,
    pub high_drive: bool,
    pub timer_mhz: u32,
    pub timebase: u32,
    pub deadline: u32,
    pub spi2: u32,
    pub uart_brr: &'static [(u32, u32)],
    // I2C bus, CR2 clock, CCR and TRISE.
    pub i2c: &'static [(u32, [u32; 3])],
    pub i2c1_pin: u32,
    pub fan: Fan,
    pub rpm: &'static [u32],
}

impl Profile {
    pub fn f4(&self) -> bool {
        self.chip.family == Family::Stm32F4
    }
    pub fn rcc(&self) -> u32 {
        if self.f4() {
            0x40023800
        } else {
            0x40021000
        }
    }
    pub fn clock_config(&self) -> u32 {
        self.rcc() + if self.f4() { 8 } else { 4 }
    }
    pub fn exti(&self) -> u32 {
        if self.f4() {
            0x40013c00
        } else {
            0x40010400
        }
    }
    pub fn gpio(&self) -> u32 {
        if self.f4() {
            0x40020000
        } else {
            0x40010800
        }
    }
    pub fn pin(&self, name: &str) -> (u32, u32) {
        let port = u32::from(name.as_bytes()[1] - b'A');
        (self.gpio() + port * 0x400, name[2..].parse().unwrap())
    }
}

use firmware_scenarios::clock_trial::{self, MHZ48, MHZ56, MHZ96};

const fn slot(
    clock: &clock_trial::ClockTrial,
    uart_brr: &'static [(u32, u32)],
    i2c: &'static [(u32, [u32; 3])],
) -> Profile {
    Profile {
        id: "mb3",
        chip: &STM32F412RE,
        vectors: 0x0800c400,
        early_vectors: Some(0x800c200),
        pins: &[
            (Input(0, 0, 0), "PA0 PB4 PC7 PC12"),
            (Output(0, 0, 0), "PA15 PB8 PB9 PB12 PB14 PC6 PC10"),
            (Alternate(2, 0, 3, 0), "PA1"),
            (Alternate(2, 0, 0, 0), "PB0"),
            (Alternate(3, 0, 0, 0), "PC8"),
            (Alternate(4, 1, 1, 1), "PA8 PB6 PB7 PC9"),
            (Alternate(5, 2, 3, 0), "PB13"),
            (Alternate(5, 0, 3, 0), "PB15"),
            (Alternate(7, 0, 1, 0), "PA9"),
            (Alternate(7, 0, 0, 0), "PA10"),
            (Alternate(8, 0, 1, 0), "PA11"),
            (Alternate(8, 0, 0, 0), "PA12"),
            (Alternate(9, 0, 0, 0), "PA6 PA7"),
        ],
        pin_count: 26,
        high: "PA15 PB8 PB9 PB12 PC10",
        inactive: "",
        exticr: [0x0, 0x2001, 0x0],
        lines: (0, 4, None, 7),
        key_rising: true,
        polled_keys: &["PC12"],
        indicator_hz: &[(0x4000_1c00, 10_000), (0x4000_2000, 10_000), (T3, 10_000)],
        cfgr: 0x100a,
        pllcfgr: clock.pll,
        high_drive: false,
        timer_mhz: clock.mhz,
        timebase: T2,
        deadline: T4,
        spi2: clock.spi,
        uart_brr,
        i2c,
        i2c1_pin: 6,
        fan: Fan {
            timer: T5,
            channel: 2,
            prescaler: 0,
            trigger: 2,
            ticks: rounded_ticks,
            active_low: false,
            rising_feedback: true,
            subtract_compare: false,
        },
        rpm: &[
            390, 660, 770, 1300, 1600, 1900, 2150, 390, 390, 660, 770, 1200, 1250, 1300, 1360,
            1410, 1510, 1560, 1600, 1700, 1900, 1980, 2150, 770, 1600, 1900,
        ],
    }
}

pub fn for_board(id: &str) -> &'static Profile {
    if id == "mb3" {
        static TRIALS: [Profile; 3] = [
            slot(
                &MHZ48,
                &[(F4_U1, 417), (F4_U6, 5000)],
                &[(I1, [24, 120, 25]), (I3, [24, 120, 25])],
            ),
            slot(
                &MHZ56,
                &[(F4_U1, 486), (F4_U6, 5833)],
                &[(I1, [28, 140, 29]), (I3, [28, 140, 29])],
            ),
            slot(
                &MHZ96,
                &[(F4_U1, 833), (F4_U6, 10000)],
                &[(I1, [48, 240, 49]), (I3, [48, 240, 49])],
            ),
        ];
        return TRIALS
            .iter()
            .find(|p| p.timer_mhz == clock_trial::selected().mhz)
            .expect("slot clock fixture");
    }
    APPLICATIONS
        .iter()
        .find(|p| p.id == id)
        .expect("register profile")
}

static APPLICATIONS: &[Profile] = &[
    Profile {
        id: "meb1",
        chip: &STM32F412RE,
        vectors: 0x08008000,
        early_vectors: None,
        pins: &[
            (Input(1, 0, 0), "PA5"),
            (Input(0, 0, 0), "PA10 PB4"),
            (
                Output(0, 0, 0),
                "PA0 PA1 PB1 PB3 PB14 PC0 PC6 PC10 PC11 PC12 PC13 PD2",
            ),
            (Output(1, 0, 0), "PB12 PC14"),
            (Alternate(1, 0, 0, 0), "PA9 PA15 PB10"),
            (Alternate(2, 0, 0, 0), "PB5"),
            (Alternate(3, 0, 0, 0), "PC7 PC8"),
            (Alternate(4, 1, 0, 1), "PA8 PB8 PB9 PC9"),
            (Alternate(5, 0, 2, 0), "PB13 PB15"),
            (Alternate(7, 0, 3, 0), "PA2 PA3 PB6 PB7"),
            (Alternate(8, 0, 3, 0), "PA11 PA12"),
            (Alternate(9, 0, 0, 0), "PA7"),
        ],
        pin_count: 36,
        high: "PB1 PB12 PC0 PC10 PC13 PC14",
        inactive: "PB3 PC11",
        exticr: [0x0, 0x1, 0x0],
        lines: (4, 5, None, 10),
        key_rising: false,
        polled_keys: &[],
        indicator_hz: &[(0x4001_0000, 100), (0x4001_0400, 100), (T2, 200)],
        cfgr: 0x100a,
        pllcfgr: 0x23002410,
        high_drive: false,
        timer_mhz: 72,
        timebase: T5,
        deadline: T4,
        spi2: 0x354,
        uart_brr: &[(F4_U1, 625), (U2, 3750)],
        i2c: &[(I1, [36, 32798, 11]), (I3, [36, 180, 37])],
        i2c1_pin: 8,
        fan: Fan {
            timer: T3,
            channel: 2,
            prescaler: 71,
            trigger: 3,
            ticks: direct_ticks,
            active_low: true,
            rising_feedback: false,
            subtract_compare: false,
        },
        rpm: &[
            470, 900, 1150, 1250, 1400, 1700, 470, 470, 600, 700, 800, 900, 1000, 1100, 1200, 1300,
            1400, 1500, 1550, 1600, 1650, 1700, 900, 1150, 1400,
        ],
    },
    Profile {
        id: "mb5",
        chip: &GD32F303RC,
        vectors: 0x08008000,
        early_vectors: None,
        pins: &[
            (Nibble(2), "PA5 PA11 PA15 PB8 PB12 PB14 PC3 PC6 PC7 PC13"),
            (Nibble(4), "PA0 PA3 PA10 PC11"),
            (Nibble(8), "PB4 PB10 PB11 PC12 PD2"),
            (Nibble(9), "PB13 PB15"),
            (Nibble(10), "PA1 PA2 PA6 PA7 PA9 PB0 PC8 PC10"),
            (Nibble(14), "PB6 PB7"),
        ],
        pin_count: 31,
        high: "PA5 PA11 PB4 PB10 PB11 PB12 PC3 PC7 PC12 PD2",
        inactive: "PC13",
        exticr: [0x300, 0x1, 0x100],
        lines: (0, 4, Some(2), 10),
        key_rising: false,
        polled_keys: &["PB11", "PC12"],
        indicator_hz: &[(T3, 1000)],
        cfgr: 0x1f840a,
        pllcfgr: 0x0,
        high_drive: false,
        timer_mhz: 72,
        timebase: T5,
        deadline: T4,
        spi2: 0x354,
        uart_brr: &[(U1, 625), (U4, 3750)],
        i2c: &[(I1, [36, 180, 37])],
        i2c1_pin: 6,
        fan: Fan {
            timer: T2,
            channel: 2,
            prescaler: 71,
            trigger: 3,
            ticks: truncated_ticks,
            active_low: false,
            rising_feedback: false,
            subtract_compare: true,
        },
        rpm: &[
            450, 900, 1050, 1250, 1500, 2000, 450, 450, 520, 900, 1050, 1250, 1400, 1450, 1500,
            1640, 1700, 1800, 2000, 900, 1250, 1500,
        ],
    },
    Profile {
        id: "vb4",
        chip: &GD32F303RC,
        vectors: 0x08008000,
        early_vectors: None,
        pins: &[
            (Nibble(2), "PA1 PA15 PB2 PB4 PB5 PB12 PB14 PC6 PC7 PC8 PC13"),
            (Nibble(4), "PA3 PB9 PC11 PD2"),
            (Nibble(8), "PA5 PB0 PB6 PB7 PC4"),
            (Nibble(9), "PB13 PB15"),
            (Nibble(10), "PA2 PA9 PA10 PA11 PB8 PC9 PC10 PC12"),
            (Nibble(14), "PB10 PB11"),
        ],
        pin_count: 32,
        high: "PA5 PA15 PB0 PB4 PB5 PB6 PB7 PB12 PC4 PC8",
        inactive: "PC13",
        exticr: [0x0, 0x1002, 0x10],
        lines: (9, 4, Some(5), 7),
        key_rising: false,
        polled_keys: &["PB6", "PB0"],
        indicator_hz: &[(0x4001_2c00, 1000)],
        cfgr: 0x804040a,
        pllcfgr: 0x0,
        high_drive: true,
        timer_mhz: 72,
        timebase: T5,
        deadline: T3,
        spi2: 0x354,
        uart_brr: &[(U4, 313), (U2, 3750)],
        i2c: &[(I2, [36, 180, 37])],
        i2c1_pin: 6,
        fan: Fan {
            timer: T4,
            channel: 3,
            prescaler: 576,
            trigger: 2,
            ticks: slow_ticks,
            active_low: false,
            rising_feedback: false,
            subtract_compare: true,
        },
        rpm: &[
            490, 860, 900, 1050, 1360, 1650, 490, 490, 600, 860, 900, 1050, 1200, 1280, 1360, 1440,
            1520, 1580, 1650, 860, 1050, 1360,
        ],
    },
    Profile {
        id: "za1",
        chip: &GD32F303RE,
        vectors: 0x08002000,
        early_vectors: None,
        pins: &[
            (Nibble(2), "PA15 PB8 PB12 PB14 PC2 PC6 PC12"),
            (Nibble(4), "PA0 PA3 PA10 PB4 PC7 PC11 PC15"),
            (Nibble(9), "PB13 PB15"),
            (Nibble(10), "PA1 PA2 PA6 PA7 PB0 PB1 PC8"),
            (Nibble(11), "PA9 PC10"),
            (Nibble(14), "PB6 PB7 PB10 PB11"),
        ],
        pin_count: 29,
        high: "PB12 PC2 PC12",
        inactive: "",
        exticr: [0x0, 0x2001, 0x0],
        lines: (0, 4, None, 7),
        key_rising: true,
        polled_keys: &["PC15"],
        indicator_hz: &[(T3, 1000)],
        cfgr: 0x834040a,
        pllcfgr: 0x0,
        high_drive: true,
        timer_mhz: 120,
        timebase: T5,
        deadline: T4,
        spi2: 0x357,
        uart_brr: &[(U2, 521), (U4, 6250), (U1, 12500)],
        i2c: &[(I1, [60, 300, 60]), (I2, [60, 300, 60])],
        i2c1_pin: 6,
        fan: Fan {
            timer: T2,
            channel: 2,
            prescaler: 960,
            trigger: 3,
            ticks: slow_ticks,
            active_low: false,
            rising_feedback: false,
            subtract_compare: true,
        },
        rpm: &[
            420, 640, 1250, 1410, 1700, 2150, 420, 420, 640, 850, 960, 1030, 1250, 1360, 1410,
            1510, 1560, 1660, 1700, 1850, 1980, 2150,
        ],
    },
];
