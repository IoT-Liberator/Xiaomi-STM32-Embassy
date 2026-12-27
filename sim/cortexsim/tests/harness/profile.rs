//! Independent expectations for shared CortexSim scenarios. Only the selector
//! comes from purifier-models. Values here must remain independent of firmware profiles.
//! For the external board and the simulated peripherals see image.rs and peripherals.rs.

use super::unit::Unit;
use purifier_models::{Hardware, Model};

/// Which board to simulate, which column to test, and what the device must call itself.
/// Keep these expectations independent of the application's profile and pin selection.
pub struct Product {
    pub board: Hardware,
    pub column: &'static str,
    pub model_line: &'static str,
}

pub fn product(model: Model) -> Product {
    match model {
        Model::Mb3 => Product {
            board: Hardware::Mb3,
            column: "3H",
            model_line: "zhimi.airpurifier.mb3",
        },
        Model::Meb1 => Product {
            board: Hardware::Meb1,
            column: "Elite",
            model_line: "zhimi.airp.meb1",
        },
        Model::Mb5 => Product {
            board: Hardware::Mb5,
            column: "4",
            model_line: "zhimi.airp.mb5",
        },
        Model::Vb4 => Product {
            board: Hardware::Vb4,
            column: "4 Pro",
            model_line: "zhimi.airp.vb4",
        },
        Model::Za1 => Product {
            board: Hardware::Za1,
            column: "Smartmi",
            model_line: "zhimi.airpurifier.za1",
        },
    }
}

/// Check the first exchange before the companion probes service 91.
pub fn assert_startup(lines: &[(u64, String)]) {
    let model = product(super::image::model()).model_line;
    let expected = format!("model {model}");
    assert!(lines.iter().any(|(_, line)| line == &expected), "missing {expected}");
    let reports = super::miio::reported_properties(lines);
    assert!(!reports.iter().any(|((service, _), _)| *service == 91), "service 91 report before the probe");
    assert!(!lines.iter().any(|(_, line)| line.strip_prefix(super::miio::EVENT)
        .is_some_and(|args| args.split_ascii_whitespace().next() == Some("91"))),
        "service 91 event before the probe");
}

type Property = (u32, u32);
enum Properties {
    Slot,
    Smartmi,
    Modern { favorite: Property },
}

pub struct Expected {
    pub spare_ram: u32,
    pub motor_irq: u32,
    pub power_bytes: std::ops::Range<usize>,
    pub air_treatment_pins: &'static [(u8, u8)],
    buses: &'static [usize],
    ids: Properties,
    pub set_filter_hours: Property,
    pub cleaned_air: [Property; 2],
    pub speed_per_hz: u32,
    pm25: [i32; 6],
    speeds: [i32; 6],
}

pub fn expected(id: &str) -> Expected {
    const FOUR_PM: [i32; 6] = [0, 20, 35, 55, 100, 150];
    const SPI4: u32 = 84;
    const SPI3: u32 = 51;
    match product(id.parse::<Model>().expect("board selector")).board {
        Hardware::Mb3 => Expected {
            spare_ram: 0x2001_0000,
            motor_irq: SPI4,
            power_bytes: super::image::POWER_WORD..super::image::POWER_WORD + 4,
            air_treatment_pins: &[],
            buses: &[1, 3],
            ids: Properties::Slot,
            set_filter_hours: (9, 2),
            cleaned_air: [(13, 1), (13, 2)],
            speed_per_hz: 1,
            pm25: [0, 35, 75, 115, 150, 250],
            speeds: [97, 192, 325, 400, 475, 537],
        },
        Hardware::Meb1 => Expected {
            spare_ram: 0x2001_0000,
            motor_irq: SPI4,
            power_bytes: 0..1,
            air_treatment_pins: &[(2, 11), (1, 3)],
            buses: &[1, 3],
            ids: Properties::Modern { favorite: (14, 1) },
            set_filter_hours: (10, 1),
            cleaned_air: [(11, 1), (11, 2)],
            speed_per_hz: 4,
            pm25: FOUR_PM,
            speeds: [470, 900, 1150, 1250, 1400, 1700],
        },
        Hardware::Mb5 => Expected {
            spare_ram: 0x2000_4000,
            motor_irq: SPI3,
            power_bytes: 0x4c..0x50,
            air_treatment_pins: &[(2, 13)],
            buses: &[1],
            ids: Properties::Modern { favorite: (9, 5) },
            set_filter_hours: (10, 1),
            cleaned_air: [(11, 1), (11, 2)],
            speed_per_hz: 4,
            pm25: FOUR_PM,
            speeds: [450, 900, 1050, 1250, 1500, 2000],
        },
        Hardware::Vb4 => Expected {
            spare_ram: 0x2000_4000,
            motor_irq: SPI3,
            power_bytes: 0x4c..0x50,
            air_treatment_pins: &[(2, 13)],
            buses: &[2],
            ids: Properties::Modern { favorite: (9, 5) },
            set_filter_hours: (10, 1),
            cleaned_air: [(11, 1), (11, 2)],
            speed_per_hz: 4,
            pm25: FOUR_PM,
            speeds: [490, 860, 900, 1050, 1360, 1650],
        },
        Hardware::Za1 => Expected {
            spare_ram: 0x2000_4000,
            motor_irq: SPI3,
            power_bytes: 0x1e0..0x1e1,
            air_treatment_pins: &[],
            buses: &[1, 2],
            ids: Properties::Smartmi,
            set_filter_hours: (9, 2),
            cleaned_air: [(13, 1), (13, 2)],
            speed_per_hz: 4,
            pm25: [0, 20, 35, 40, 55, 150],
            speeds: [420, 640, 1250, 1410, 1700, 2150],
        },
    }
}

/// Where a model keeps the common properties.
pub struct Ids {
    pub power: (u32, u32),
    pub mode: (u32, u32),
    pub pm25: (u32, u32),
    pub temperature: (u32, u32),
    pub humidity: (u32, u32),
    pub rpm: (u32, u32),
    pub life: (u32, u32),
    pub hours: (u32, u32),
    pub lock: (u32, u32),
    pub sound: (u32, u32),
    pub light: (u32, u32),
    pub favorite: (u32, u32),
}

impl Unit {
    pub fn expected(&self) -> Expected {
        expected(self.id)
    }

    /// The bus of the settings memory comes first.
    pub fn buses(&self) -> &'static [usize] {
        self.expected().buses
    }

    /// PM2.5 and speed in the units reported by the board.
    pub fn anchors(&self) -> ([i32; 6], [i32; 6]) {
        let p = self.expected();
        (p.pm25, p.speeds)
    }

    pub fn ids(&self) -> Ids {
        match self.expected().ids {
            Properties::Slot => Ids {
                power: (2, 2),
                mode: (2, 5),
                pm25: (3, 6),
                temperature: (3, 8),
                humidity: (3, 7),
                rpm: (10, 8),
                life: (4, 3),
                hours: (4, 5),
                lock: (7, 1),
                sound: (5, 1),
                light: (6, 1),
                favorite: (10, 10),
            },
            Properties::Smartmi => Ids {
                power: (2, 1),
                mode: (2, 5),
                pm25: (3, 6),
                temperature: (3, 8),
                humidity: (3, 7),
                rpm: (10, 11),
                life: (4, 3),
                hours: (4, 5),
                lock: (7, 1),
                sound: (5, 1),
                light: (6, 1),
                favorite: (10, 10),
            },
            Properties::Modern { favorite } => Ids {
                power: (2, 1),
                mode: (2, 4),
                pm25: (3, 4),
                temperature: (3, 7),
                humidity: (3, 1),
                rpm: (9, 1),
                life: (4, 1),
                hours: (4, 3),
                lock: (8, 1),
                sound: (6, 1),
                light: (13, 2),
                favorite,
            },
        }
    }
}

/// The first fan start may take up to 3000 ms:
/// the firmware reads the 8 KiB EEPROM twice before it runs the motor, at
/// 100 kHz (about 1.9 s), while the boot logo takes about 0.4 s of the same time
/// (CortexSim's docs/SCENARIO_TIMING.md, `safety.rs`). Only waits for the first start use
/// it; a scenario's own limit is kept when it is larger.
pub const FIRST_START_MS: u64 = 3000;

/// Fan clocks of the image, Hz: a quarter of the speed in rpm.
pub mod hz {
    /// Auto with the simulated sensor at rest, corrected to 50 µg/m³.
    pub const AUTO: u32 = 192;
    /// Sleep, also Auto in clean air and without a reading.
    pub const LOWEST: u32 = 97;
    /// Manual levels 1 to 3.
    pub const MANUAL: [u32; 3] = [192, 400, 475];
}
