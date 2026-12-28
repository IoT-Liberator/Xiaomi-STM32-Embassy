//! Same serial startup and safety scenarios for original firmware and candidate images.
//! A full 3H capture starts at its loader. Transfers and ELFs start at the application.
//! See ../README.md for private inputs and the scope of each observation.
mod exceptions;
#[path = "../../cortexsim/tests/harness/mod.rs"]
mod harness;
mod oracle;
mod profiles;
mod scenario;
mod source;
mod uart;

use cortexsim_core::cpu::Memory;
use cortexsim_purifier::{
    board::{Board, Options},
    devices::fan::FanParams,
    product::{Product, ProductBoard, ProductOptions},
};
use harness::sim::Machine;
use oracle::Observation;
use purifier_models::{Hardware, Model};
use source::Source;

struct Profile {
    id: &'static str,
    model: &'static str,
    oled_board: Option<Hardware>,
    expectations: &'static profiles::Expectations,
    network: &'static str,
}

impl Profile {
    fn new(id: &'static str) -> Self {
        // The STM32F0 simulation targets have no installable slot profile.
        let (model, oled_board) = match firmware_scenarios::segmented_model(id) {
            Some(model) => (model, None),
            None => {
                let product = harness::profile::product(id.parse::<Model>().expect("board"));
                (product.model_line, Some(product.board))
            }
        };
        Self {
            id,
            model,
            oled_board,
            expectations: profiles::for_selector(id),
            network: "offline",
        }
    }

    pub fn queries(&self) -> &'static [(profiles::Address, i32)] {
        self.expectations.queries
    }

    /// Keep simulator coverage gaps separate from exceptions to the behavioural oracle.
    /// A known access in the original is never permitted for a candidate.
    fn known_access(&self, addr: u32, write: bool) -> bool {
        match self.id {
            "mb4" | "mb4a" => matches!(
                (addr, write),
                (0x4000_2004, _) | (0x4000_2008, false) | (0x4000_5808, true)
            ),
            "rmb1" => matches!(
                (addr, write),
                (0x4000_2004 | 0x4800_1420, _) | (0x4000_5408 | 0x4000_5808, true)
            ),
            _ if !write => false,
            _ => match self.oled_board.expect("unregistered segment panel") {
                Hardware::Mb3 | Hardware::Meb1 => false,
                Hardware::Mb5 => matches!(addr, 0xe17f | 0x4000_0444 | 0x4001_3420),
                Hardware::Vb4 => matches!(
                    addr,
                    0xe17f | 0x0802_6e07..=0x0802_76b4 | 0x4001_2c20 | 0x4001_3440
                ),
                Hardware::Za1 => matches!(addr, 0x4000_0444 | 0x4001_3420),
            },
        }
    }

    fn observe(
        &self,
        image: &[u8],
        original: bool,
        compare: bool,
    ) -> Result<Observation, &'static str> {
        if self.oled_board == Some(Hardware::Mb3) {
            let options = Options {
                fan: FanParams::bench_3h(),
                instant_log_uart: false,
                filter_tag: true,
                ..Default::default()
            };
            let mut board = if original {
                if image.len() != 512 * 1024 {
                    return Err("expected complete flash");
                }
                Board::from_flash_image(image, options)
            } else {
                use cortexsim_purifier::elf::{Elf, Segment};
                use purifier_models::MB3_SLOT;
                let slot = Elf {
                    entry: 0,
                    segments: vec![Segment {
                        paddr: MB3_SLOT.slot_base,
                        data: image.to_vec(),
                    }],
                    symbols: Vec::new(),
                    markers: Vec::new(),
                };
                Board::from_image(slot, MB3_SLOT.slot_base + MB3_SLOT.vector_offset, options)
            }
            .map_err(|_| "invalid 3H image")?;
            board.mcu.stop_on_strict = false;
            board.pms.borrow_mut().header = 0x44;
            let source = original.then_some((board.mcu.chip.flash_base, image));
            self.exercise(
                &mut board,
                Board::set_door,
                |b| b.fan.borrow().run_episodes,
                |b| b.reset_log.len(),
                source,
                compare,
            )
        } else {
            // Compare this product's transfer and UART contract. A hardware
            // reference used for register tests could select another revision.
            let p = Product::by_id(self.id).ok_or("missing simulator profile")?;
            let options = ProductOptions {
                pms_control: true,
                filter_tag: true,
                ..Default::default()
            };
            let mut board = if original || p.chip.family != cortexsim_core::chip::Family::Stm32F0 {
                ProductBoard::from_transfer(p, image, options)
            } else {
                ProductBoard::new(p, image, options)
            }
            .map_err(|_| "invalid product image")?;
            board.mcu.stop_on_strict = false;
            if !original && p.chip.family == cortexsim_core::chip::Family::Stm32F0 {
                firmware_scenarios::seed_segment_panel_marker(&mut board.mcu);
            }
            let source = if original {
                Some((
                    p.load,
                    p.payload(image).map_err(|_| "invalid transfer payload")?,
                ))
            } else {
                None
            };
            self.exercise(
                &mut board,
                ProductBoard::set_guard,
                |b| b.fan.borrow().run_episodes,
                |b| b.reset_log.len(),
                source,
                compare,
            )
        }
    }

    fn exercise<B: Machine>(
        &self,
        board: &mut B,
        door: fn(&mut B, bool),
        episodes: fn(&B) -> u64,
        resets: fn(&B) -> usize,
        source: Option<(u32, &[u8])>,
        compare: bool,
    ) -> Result<Observation, &'static str> {
        board.mcu().sys.strict.on.set(true);
        board.host().network = self.network.into();
        board.host().country = Some("EU".into());
        board.host().mac = Some("020000000001".into());
        let sample = scenario::Experiment {
            profile: self,
            board,
            original: source.is_some(),
            replies: 0,
        }
        .run(door, episodes, compare);
        let mcu = board.mcu();
        if resets(board) != 0 {
            return Err("unexpected reset");
        }
        if let Some((start, bytes)) = source {
            if bytes
                .iter()
                .enumerate()
                .any(|(i, b)| mcu.mem.read8_raw(start + i as u32) != *b)
            {
                return Err("original image changed");
            }
        }
        sample
    }
}

fn check(id: &'static str) {
    if std::env::var_os("PEMU_UART_CANDIDATE").is_some() {
        assert!(
            std::env::var_os("PEMU_COMPARE").is_none(),
            "cannot bypass paired run"
        );
        let bytes = Source::candidate(id).expect("candidate image");
        let version = source::pinned_version(id);
        let mut pass = true;
        for network in ["offline", "cloud"] {
            let profile = Profile {
                network,
                ..Profile::new(id)
            };
            pass &= oracle::check_candidate(id, version, profile.observe(&bytes, false, true));
        }
        assert!(pass, "candidate UART contract");
        return;
    }
    let source = Source::load(id);
    let mut profile = Profile::new(id);
    let Some(pin) = &source.pin else {
        profile
            .observe(&source.image, true, false)
            .expect("OEM startup");
        return;
    };
    let mut pin = pin.clone();
    let bytes = Source::candidate(id).expect("candidate image");
    let mut pass = true;
    for network in ["offline", "cloud"] {
        profile.network = network;
        pin.network = network;
        eprintln!("{id} OEM network={network}");
        let reference = profile.observe(&source.image, true, true);
        let candidate = profile.observe(&bytes, false, true);
        pass &= oracle::report(&pin, reference, candidate);
    }
    assert!(pass, "comparison failed");
}

macro_rules! stock_images {
    ($($id:ident),*) => {
        #[test]
        fn every_comparison_has_one_pin() {
            source::check_inventory(&[$(stringify!($id)),*]);
        }
        $(
            #[test]
            #[ignore = "requires a local stock image"]
            fn $id() {
                check(stringify!($id))
            }
        )*
    };
}
stock_images! { mb3, meb1, mb5, vb4, za1, mb4, mb4a, rmb1 }

#[test]
fn slot_loader_follows_the_board_when_the_radio_identity_changes() {
    let alias = Profile {
        id: "regional-variant",
        model: "test.airpurifier.regional",
        ..Profile::new("mb3")
    };
    // Empty input distinguishes the slot loader's length check from a
    // product lookup without executing any firmware.
    assert!(matches!(
        alias.observe(&[], true, true),
        Err("expected complete flash")
    ));
}
