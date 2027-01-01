// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
//! Stdio protocol adapter. Only connected peripherals expose controls.
use crate::assembly::*;
use crate::cosim::{cut_power, CosimBoard, Setup};
use crate::devices::{filter_tag, Ntag, Password};
mod storage;
#[cfg(test)]
use cortexsim_core::chip::Family;
use cortexsim_core::mcu::{Mcu, Stop};
use cortexsim_core::{chip::Model, f0};
use std::sync::OnceLock;

/// Keep the protocol-1 enumeration stable for clients that read the list
/// before opening a board. This ordering does not affect the assembly catalogue.
pub fn protocol_boards() -> impl Iterator<Item = &'static Product> {
    let mut boards = PRODUCTS;
    boards.sort_unstable_by_key(|board| match board.id {
        "mb3" => (0, board.id),
        "meb1" => (1, board.id),
        _ => (2, board.id),
    });
    boards.into_iter()
}

/// Machine-readable registry for clients which do not link this crate.
pub fn metadata_json() -> String {
    use std::fmt::Write as _;
    let mut json = String::from("{\"version\":1,\"boards\":[");
    for (i, p) in protocol_boards().enumerate() {
        assert!(p
            .id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
        if i != 0 {
            json.push(',');
        }
        write!(
            json,
            "{{\"name\":\"{}\",\"app_vectors\":{},\"link_uart\":{},\"pm_uart\":{}}}",
            p.id, p.vectors, p.miio, p.particles
        )
        .expect("write board metadata");
    }
    json.push_str("]}");
    json
}

// Protocol 1 borrows these for the server lifetime. Resolve all port
// descriptions once, from the chip and the population of each assembly.
struct Ports {
    uarts: Vec<(usize, u32)>,
    inputs: Vec<&'static str>,
}

fn ports(p: &Product) -> &'static Ports {
    static REGISTRY: OnceLock<Vec<Ports>> = OnceLock::new();
    let entries = REGISTRY.get_or_init(|| {
        PRODUCTS
            .iter()
            .map(|product| {
                let mut uarts: Vec<_> = product
                    .chip
                    .periphs
                    .iter()
                    .filter_map(|descriptor| match descriptor.model {
                        Model::UsartV1 { index } | Model::F0(f0::Kind::Usart { index }) => {
                            Some((index as usize, descriptor.base))
                        }
                        _ => None,
                    })
                    .collect();
                // Protocol 1 enumerates by port number. A chip's memory map
                // can put the APB1 registers before USART1 on APB2.
                uarts.sort_unstable_by_key(|&(port, _)| port);
                let mut inputs = vec![
                    "door_open",
                    "fan_stalled",
                    "pm1",
                    "pm25",
                    "pm10",
                    "pm_index",
                    "pm_flag",
                    "pm_period_ms",
                ];
                if product.lid.is_some() {
                    inputs.push("lid_open");
                }
                if product.has_climate() {
                    inputs.extend(["temperature_deci_c", "humidity_permille"]);
                }
                if product.reader_reset != NONE {
                    inputs.extend(["filter_tag", "filter_used_s"]);
                }
                match product.touch_device {
                    Some(TouchDevice::Dedicated { .. }) => inputs.push("touch"),
                    Some(TouchDevice::SharedReader { .. }) => inputs.push("touch_keys"),
                    None => (),
                }
                let keys = ["key_0", "key_1", "key_2"];
                inputs.extend_from_slice(&keys[..product.keys.len()]);
                if product.keys.len() == 1 {
                    inputs.push("button");
                }
                Ports { uarts, inputs }
            })
            .collect()
    });
    &entries[PRODUCTS
        .iter()
        .position(|q| q.id == p.id)
        .expect("registered assembly")]
}

pub fn open_product(p: &'static Product, s: Setup) -> Result<Box<dyn CosimBoard>, String> {
    open_with_stimuli(p, s, reference_stimuli(p))
}

/// Attach the same external host to a different particle or fan stimulus.
pub fn open_with_stimuli(
    p: &'static Product,
    s: Setup,
    stimuli: ProductOptions,
) -> Result<Box<dyn CosimBoard>, String> {
    let opts = ProductOptions {
        host_step_ms: 0,
        after_reset: s.after_reset,
        ..stimuli
    };
    Ok(Box::new(ProductBoard::from_image(
        p, s.image, s.start, opts,
    )?))
}

fn range(name: &str, v: i64, lo: i64, hi: i64) -> Result<i64, String> {
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{name} takes {lo} to {hi}, not {v}"))
    }
}

/// Put a filter with a tag in, or take it out. The same one comes back with what is
/// written on it.
fn fit_filter(tag: &mut Option<Ntag>, taken_out: &mut Option<Ntag>, fitted: bool) {
    if !fitted {
        *taken_out = tag.take().or(taken_out.take());
    } else if tag.is_none() {
        *tag = Some(
            taken_out
                .take()
                .unwrap_or_else(|| filter_tag(SYNTHETIC_TAG_UID, Password::Any)),
        );
    }
}

/// Page of the tag with the weighted seconds of use, least significant byte first.
const USE_PAGE: usize = 8;

fn set_filter_use(tag: &mut Option<Ntag>, seconds: i64) -> Result<(), String> {
    let seconds = range("filter_used_s", seconds, 0, u32::MAX.into())? as u32;
    let tag = tag
        .as_mut()
        .ok_or("filter_used_s needs a tag, see filter_tag")?;
    tag.pages[USE_PAGE] = seconds.to_le_bytes();
    Ok(())
}

fn filter_use(tag: &Option<Ntag>) -> Option<(&'static str, i64)> {
    tag.as_ref().map(|t| {
        (
            "filter_used_s",
            u32::from_le_bytes(t.pages[USE_PAGE]).into(),
        )
    })
}

const LEDS: [&str; 5] = [
    "led_0_permille",
    "led_1_permille",
    "led_2_permille",
    "led_3_permille",
    "led_4_permille",
];

impl CosimBoard for ProductBoard {
    fn mcu(&self) -> &Mcu {
        &self.mcu
    }
    fn mcu_mut(&mut self) -> &mut Mcu {
        &mut self.mcu
    }
    fn run_until_ns(&mut self, ns: u64) -> Stop {
        ProductBoard::run_until_ns(self, ns)
    }
    fn uarts(&self) -> &'static [(usize, u32)] {
        &ports(self.product).uarts
    }
    fn link_uart(&self) -> usize {
        self.product.miio
    }
    fn sent(&self, uart: usize) -> &[(u64, u8)] {
        &self.serial[uart]
    }
    fn resets(&self) -> &[(u64, &'static str)] {
        &self.reset_log
    }
    fn pin_reset(&mut self) {
        ProductBoard::pin_reset(self)
    }
    fn power_cut(&mut self) {
        cut_power(&mut self.mcu, self.start);
        self.ee.borrow_mut().power_cut();
        if let Some(d) = &self.sht3x {
            d.borrow_mut().power_cut();
        }
        if let Some(d) = &self.sht4x {
            d.borrow_mut().power_cut();
        }
        if let Some(d) = &self.gas {
            d.borrow_mut().power_cut();
        }
        if let Display::Digits(d) = &self.display {
            d.borrow_mut().power_cut();
        }
        self.reset_log.push((self.mcu.ns(), "power"));
    }
    fn persistent_memory(&self) -> Option<Box<dyn crate::cosim::PersistentMemory>> {
        Some(Box::new(storage::Eeprom(self.ee.clone())))
    }
    fn inputs(&self) -> &'static [&'static str] {
        &ports(self.product).inputs
    }
    fn set_input(&mut self, name: &str, v: i64) -> Result<(), String> {
        if !self.inputs().contains(&name) {
            return Err(format!(
                "no input {name:?}; this board has {}",
                self.inputs().join(", ")
            ));
        }
        let on = || range(name, v, 0, 1).map(|v| v == 1);
        let word = || range(name, v, 0, 0xFFFF).map(|v| v as u16);
        match name {
            "touch" => self.set_dedicated_touch(on()?),
            "button" => self.set_key(0, on()?),
            "door_open" => self.set_guard(on()?),
            "lid_open" => self.set_lid(on()?),
            "key_0" => self.set_key(0, on()?),
            "key_1" => self.set_key(1, on()?),
            "key_2" => self.set_key(2, on()?),
            "touch_keys" => self.set_touch(range(name, v, 0, 15)? as u8),
            "fan_stalled" => {
                let on = on()?;
                self.fan.borrow_mut().set_stalled(self.now_ps(), on);
            }
            "pm1" => self.pms.borrow_mut().pm1 = word()?,
            "pm25" => self.pms.borrow_mut().pm25 = word()?,
            "pm10" => self.pms.borrow_mut().pm10 = word()?,
            "pm_index" => self.pms.borrow_mut().words[0] = word()?,
            "pm_flag" => self.pms.borrow_mut().words[9] = word()?,
            "pm_period_ms" => {
                self.pms.borrow_mut().period_ms = range(name, v, 0, 3_600_000)? as u64
            }
            "temperature_deci_c" => {
                let t = range(name, v, -450, 1300)? as i32;
                if let Some(d) = &self.sht3x {
                    d.borrow_mut().temp_deci_c = t;
                }
                if let Some(d) = &self.sht4x {
                    d.borrow_mut().temp_deci_c = t;
                }
            }
            "humidity_permille" => {
                let h = range(name, v, 0, 1000)? as u32;
                if let Some(d) = &self.sht3x {
                    d.borrow_mut().rh_permille = h;
                }
                if let Some(d) = &self.sht4x {
                    d.borrow_mut().rh_permille = h;
                }
            }
            "filter_tag" | "filter_used_s" => {
                let tag = &mut self
                    .rfid
                    .as_ref()
                    .expect("a board with a reader")
                    .borrow_mut()
                    .tag;
                if name == "filter_tag" {
                    fit_filter(tag, &mut self.filter_taken_out, on()?);
                } else {
                    set_filter_use(tag, v)?;
                }
            }
            _ => unreachable!("{name} is in the list"),
        }
        Ok(())
    }
    fn observe(&self) -> Vec<(&'static str, i64)> {
        let (f, b) = (self.fan.borrow(), self.buzzer.borrow());
        let mut v = vec![
            ("fan_clock_hz", f.clock_hz() as i64),
            ("fan_rpm", f.rpm().round() as i64),
            ("fan_runs", f.run_episodes as i64),
            ("fan_fg_pulses", f.fg_pulses as i64),
            ("display_on", self.display.on() as i64),
            ("display_data_bytes", self.display.counts().0 as i64),
            (
                "buzzer_hz",
                if b.toggling() {
                    b.freq_hz().round() as i64
                } else {
                    0
                },
            ),
            ("pm_frames_sent", self.pms.borrow().frames_sent as i64),
        ];
        v.extend(
            LEDS.into_iter()
                .zip(&self.indicators)
                .map(|(n, l)| (n, (l.borrow().duty() * 1000.0).round() as i64)),
        );
        if let Some(reader) = &self.rfid {
            v.extend(filter_use(&reader.borrow().tag));
        }
        // What charges the air, high is on.
        if let Display::Ssd1327(d) = &self.display {
            v.push(("display_contrast", d.borrow().contrast.into()));
        }
        if self.product.fan_brake != NONE {
            v.push(("fan_brake", f.brake_asserted() as i64));
        }
        // Protocol 1 observers may use the pin names when these routes exist.
        for (name, pin) in [
            ("led_pa6_permille", (0, 6)),
            ("led_pa7_permille", (0, 7)),
            ("led_pb0_permille", (1, 0)),
        ] {
            if let Some(i) = self.product.indicators.iter().position(|p| *p == pin) {
                v.push((
                    name,
                    (self.indicators[i].borrow().duty() * 1000.).round() as i64,
                ));
            }
        }
        v.extend(
            self.product
                .treatment_outputs()
                .iter()
                .map(|&(name, (port, pin))| (name, self.mcu.sys.p.f4.level(port, pin) as i64)),
        );
        v
    }
    fn describe(&self, addr: u32) -> String {
        ProductBoard::describe(self, addr)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn metadata_names_and_values_are_stable() {
        assert_eq!(
            metadata_json(),
            concat!(
                r#"{"version":1,"boards":["#,
                r#"{"name":"mb3","app_vectors":134267392,"link_uart":1,"pm_uart":6},"#,
                r#"{"name":"meb1","app_vectors":134250496,"link_uart":1,"pm_uart":2},"#,
                r#"{"name":"mb4","app_vectors":134225920,"link_uart":1,"pm_uart":2},"#,
                r#"{"name":"mb4a","app_vectors":134225920,"link_uart":1,"pm_uart":2},"#,
                r#"{"name":"mb5","app_vectors":134250496,"link_uart":1,"pm_uart":4},"#,
                r#"{"name":"mb5a","app_vectors":134267392,"link_uart":1,"pm_uart":3},"#,
                r#"{"name":"rmb1","app_vectors":134225920,"link_uart":2,"pm_uart":1},"#,
                r#"{"name":"vb4","app_vectors":134250496,"link_uart":4,"pm_uart":2},"#,
                r#"{"name":"za1","app_vectors":134225920,"link_uart":2,"pm_uart":4}]}"#,
            ),
        );
    }

    use super::*;
    use crate::elf::{Elf, Segment};

    /// A vector table and a core that spins.
    fn spinning(at: u32) -> Setup {
        let words = [0x2000_1000u32, at + 9, 0xE7FE_E7FE];
        let data = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let image = Elf {
            entry: 0,
            segments: vec![Segment { paddr: at, data }],
            symbols: vec![],
            markers: vec![],
        };
        Setup {
            image,
            start: at,
            after_reset: AfterReset::Boot,
        }
    }

    #[test]
    fn every_board_opens_and_takes_its_inputs() {
        let mut links = vec![];
        for e in protocol_boards() {
            let mut b = open_product(e, spinning(e.vectors)).unwrap();
            assert_eq!(b.run_until_ns(1_000_000), Stop::Reached, "{}", e.id);
            links.push((e.id, b.link_uart()));
            assert!(b.uarts().iter().any(|u| u.0 == b.link_uart()));
            for u in b.uarts() {
                assert!(
                    b.mcu().chip.periphs.iter().any(|p| p.base == u.1),
                    "{} {u:x?}",
                    e.id
                );
            }
            for i in b.inputs() {
                b.set_input(i, 1)
                    .unwrap_or_else(|x| panic!("{}: {x}", e.id));
                assert!(b.set_input(i, -1000).is_err(), "{} {i}", e.id);
            }
            assert!(b.set_input("nothing", 1).is_err());
            assert!(!b.observe().is_empty());
            b.power_cut();
            b.pin_reset();
            assert_eq!(b.run_until_ns(3_000_000), Stop::Reached, "{}", e.id);
            assert_eq!(
                b.resets().iter().map(|r| r.1).collect::<Vec<_>>(),
                ["power", "NRST"]
            );
        }
        assert_eq!(
            links,
            [
                ("mb3", 1),
                ("meb1", 1),
                ("mb4", 1),
                ("mb4a", 1),
                ("mb5", 1),
                ("mb5a", 1),
                ("rmb1", 2),
                ("vb4", 4),
                ("za1", 2)
            ]
        );
    }

    #[test]
    fn a_power_cut_clears_the_flags_of_earlier_resets() {
        for e in PRODUCTS {
            let mut b = open_product(e, spinning(e.vectors)).unwrap();
            let csr = if b.mcu().chip.family == Family::Stm32F4 {
                0x4002_3874
            } else {
                0x4002_1024
            };
            let watchdog = |b: &dyn CosimBoard| {
                let sys = &b.mcu().sys;
                sys.p.probe_read(sys, csr, 4) >> 29 & 1
            };
            b.mcu_mut().system_reset(1 << 29, None);
            assert_eq!(watchdog(&*b), 1, "{}: nobody cleared it", e.id);
            b.power_cut();
            assert_eq!(watchdog(&*b), 0, "{}", e.id);
        }
    }

    #[test]
    fn a_filter_goes_in_and_out() {
        for e in PRODUCTS.iter().filter(|e| e.reader_reset != NONE) {
            let mut b = open_product(e, spinning(e.vectors)).unwrap();
            let used = |b: &dyn CosimBoard| {
                b.observe()
                    .iter()
                    .find(|v| v.0 == "filter_used_s")
                    .map(|v| v.1)
            };
            assert_eq!(used(&*b), None, "{}: no tag at first", e.id);
            assert!(b.set_input("filter_used_s", 5).is_err());
            b.set_input("filter_tag", 1).unwrap();
            assert_eq!(used(&*b), Some(0));
            b.set_input("filter_used_s", 0x0102_0304).unwrap();
            // Out and in again: the same filter. In twice changes nothing.
            for fitted in [0, 0, 1, 1] {
                b.set_input("filter_tag", fitted).unwrap();
                assert_eq!(used(&*b), (fitted == 1).then_some(0x0102_0304), "{}", e.id);
            }
            let outputs: Vec<_> = b
                .observe()
                .iter()
                .map(|v| v.0)
                .filter(|n| ["ionizer", "plasma", "uv"].contains(n))
                .collect();
            let expected: &[&str] = match e.id {
                "mb5" | "vb4" => &["ionizer"],
                "meb1" => &["plasma", "uv"],
                _ => &[],
            };
            assert_eq!(outputs, expected, "{}", e.id);
        }
    }

    #[test]
    fn a_loader_in_the_image_is_not_overwritten() {
        for p in [&MEB1, &ZA1] {
            let b = open_product(p, spinning(0x0800_0000)).unwrap();
            assert_eq!(b.mcu().sys.strict_errors(), 0);
            let mut b = b;
            use cortexsim_core::cpu::Memory;
            assert_eq!(b.mcu_mut().mem.read32(0x0800_0004), 0x0800_0009);
        }
    }
}
