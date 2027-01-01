//! Same serial startup and safety scenarios for original firmware and candidate images.
//! A full 3H capture starts at its loader. Transfers start at the application.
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
use purifier_profiles::{BufferedModel, Hardware};
use source::Source;

struct Profile {
    selector: &'static str,
    model_line: &'static str,
    oled_reference_board: Option<Hardware>,
    expectations: &'static profiles::Expectations,
    network: &'static str,
}

impl Profile {
    fn new(selector: &'static str) -> Self {
        // The STM32F0 simulation targets have no installable slot profile.
        let (model_line, oled_reference_board) = match firmware_scenarios::segmented_model(selector)
        {
            Some(model) => (model, None),
            None => {
                let model = selector.parse::<BufferedModel>().expect("product selector");
                let product = harness::profile::product(model);
                (product.model_line, Some(product.board))
            }
        };
        Self {
            selector,
            model_line,
            oled_reference_board,
            expectations: profiles::for_selector(selector),
            network: "offline",
        }
    }

    pub fn queries(&self) -> &'static [(profiles::Address, i32)] {
        self.expectations.queries
    }

    /// Keep simulator coverage gaps separate from exceptions to the behavioural oracle.
    /// The exact reference selector owns its known accesses. A known access
    /// in the original is never permitted for a candidate.
    fn known_access(&self, addr: u32, write: bool) -> bool {
        match self.selector {
            "mb4" | "mb4a" => matches!(
                (addr, write),
                (0x4000_2004, _) | (0x4000_2008, false) | (0x4000_5808, true)
            ),
            "rmb1" => matches!(
                (addr, write),
                (0x4000_2004 | 0x4800_1420, _) | (0x4000_5408 | 0x4000_5808, true)
            ),
            _ if !write => false,
            "mb5" => matches!(addr, 0xe17f | 0x4000_0444 | 0x4001_3420),
            "vb4" => matches!(
                addr,
                0xe17f | 0x0802_6e07..=0x0802_76b4 | 0x4001_2c20 | 0x4001_3440
            ),
            "za1" => matches!(addr, 0x4000_0444 | 0x4001_3420),
            _ => false,
        }
    }

    fn observe(
        &self,
        image: &[u8],
        original: bool,
        compare: bool,
    ) -> Result<Observation, &'static str> {
        if self.oled_reference_board == Some(Hardware::AcM6B01) {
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
                let layout = purifier_profiles::Target::Buffered(BufferedModel::Mb3)
                    .memory()
                    .slot();
                let slot = Elf {
                    entry: 0,
                    segments: vec![Segment {
                        paddr: layout.slot_base,
                        data: image.to_vec(),
                    }],
                    symbols: Vec::new(),
                    markers: Vec::new(),
                };
                Board::from_image(slot, layout.slot_base + layout.vector_offset, options)
            }
            .map_err(|_| "invalid 3H image")?;
            board.mcu.stop_on_strict = false;
            board.pms.borrow_mut().header = 0x44;
            let source = original.then_some((board.mcu.chip.flash_base, image));
            self.exercise(
                &mut board,
                |b| b.reset_log.len(),
                source,
                |experiment| {
                    experiment.run(Board::set_door, |b| b.fan.borrow().run_episodes, compare)
                },
            )
        } else {
            // Compare this product's transfer and UART contract. A hardware
            // reference used for register tests could select another revision.
            let p = Product::by_id(self.selector).ok_or("missing simulator profile")?;
            let options = ProductOptions {
                pms_control: true,
                filter_tag: true,
                ..Default::default()
            };
            let mut board = ProductBoard::from_transfer(p, image, options)
                .map_err(|_| "invalid product image")?;
            board.mcu.stop_on_strict = false;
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
                |b| b.reset_log.len(),
                source,
                |experiment| {
                    let sample = experiment.run(
                        ProductBoard::set_guard,
                        |b| b.fan.borrow().run_episodes,
                        compare,
                    )?;
                    if compare {
                        if let Some(expected) = &self.expectations.motor_sweep {
                            experiment.check_motor_sweep(expected)?;
                        }
                    }
                    Ok(sample)
                },
            )
        }
    }

    fn exercise<B: Machine>(
        &self,
        board: &mut B,
        resets: fn(&B) -> usize,
        source: Option<(u32, &[u8])>,
        run: impl FnOnce(&mut scenario::Experiment<'_, B>) -> Result<Observation, &'static str>,
    ) -> Result<Observation, &'static str> {
        board.mcu().sys.strict.on.set(true);
        board.host().network = self.network.into();
        board.host().country = Some("EU".into());
        board.host().mac = Some("020000000001".into());
        let sample = run(&mut scenario::Experiment {
            profile: self,
            board,
            original: source.is_some(),
            replies: 0,
            first_drive: None,
        });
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
// Register the exact selector from purifiers.txt and profiles.rs. For a
// transfer image, the pinned CortexSim Product registry must contain that
// selector even when the packed-image scenarios reuse another board.
stock_images! { mb3, meb1, mb5, vb4, za1, mb4, mb4a, rmb1 }

#[test]
fn slot_loader_follows_the_board_when_the_radio_identity_changes() {
    let alias = Profile {
        selector: "regional-variant",
        model_line: "test.airpurifier.regional",
        ..Profile::new("mb3")
    };
    // Empty input distinguishes the slot loader's length check from a
    // product lookup without executing any firmware.
    assert!(matches!(
        alias.observe(&[], true, true),
        Err("expected complete flash")
    ));
}

#[test]
fn a_regional_variant_does_not_inherit_the_references_known_accesses() {
    let reference = Profile::new("vb4");
    let address = 0x0802_6e07;
    assert!(reference.known_access(address, true));
    let alias = Profile {
        selector: "regional-variant",
        ..reference
    };
    assert_eq!(alias.oled_reference_board, Some(Hardware::AcM15ScB01));
    assert!(!alias.known_access(address, true));
}
