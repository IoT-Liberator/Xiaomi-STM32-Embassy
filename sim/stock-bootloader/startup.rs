//! Start an original image on each supported controller. A full capture
//! starts at the loader. A transfer starts at the reset handler in its payload.
//! Both must identify the product, announce a version and poll the host.
#[path = "../cortexsim/tests/harness/mod.rs"]
mod harness;
use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::{Mcu, Stop};
use cortexsim_purifier::{
    board::{Board, Options},
    product::{Product, ProductBoard, ProductOptions},
};
use slot_image::{Hardware, Model};

/// Stock transfer images attempt writes to locked flash, its boot alias
/// and timer registers absent from the model. Restrict these observations
/// to the observed family and direction. Verify that flash did not change.
fn check_accesses(mcu: &Mcu, hardware: Hardware) {
    let events = mcu.sys.strict.errors.borrow();
    for event in events.iter() {
        let known = match hardware {
            Hardware::Mb3 | Hardware::Meb1 => false,
            Hardware::Mb5 => matches!(event.addr, 0xe17f | 0x4000_0444 | 0x4001_3420),
            Hardware::Vb4 => matches!(
                event.addr,
                0xe17f | 0x0802_6e07..=0x0802_76b4 | 0x4001_2c20 | 0x4001_3440
            ),
            Hardware::Za1 => matches!(event.addr, 0x4000_0444 | 0x4001_3420),
        };
        assert!(
            event.write && known,
            "unexpected stock access at {:#x}",
            event.addr
        );
    }
    eprintln!(
        "{}: {} recorded model exceptions",
        hardware.reference().id(),
        events.len()
    );
}

fn configure_host(mcu: &mut Mcu, host: &mut cortexsim_purifier::miio::MiioHost) {
    // Collect all accesses for check_accesses, including those after the first.
    mcu.stop_on_strict = false;
    host.country = Some("EU".into());
    host.mac = Some("020000000001".into());
}

fn unchanged(mcu: &Mcu, start: u32, input: &[u8]) {
    assert!(
        input
            .iter()
            .enumerate()
            .all(|(offset, byte)| mcu.mem.read8_raw(start + offset as u32) == *byte),
        "stock image changed"
    );
}

fn boot(model: Model) {
    let product = harness::profile::product(model);
    let id = product.board.reference().id();
    let key = format!("PEMU_{}_STOCK", id.to_ascii_uppercase());
    let path = std::env::var_os(&key).unwrap_or_else(|| panic!("provide {key}"));
    let bytes = std::fs::read(path).unwrap_or_else(|_| panic!("cannot read {key}"));
    let (lines, resets) = match product.board {
        Hardware::Mb3 => {
            assert_eq!(bytes.len(), 512 * 1024, "expected complete flash");
            let mut board =
                Board::from_flash_image(&bytes, Options::default()).expect("full flash");
            configure_host(&mut board.mcu, &mut board.host);
            assert!(board.run_ms(8000) == Stop::Reached);
            check_accesses(&board.mcu, product.board);
            unchanged(&board.mcu, board.mcu.chip.flash_base, &bytes);
            (board.host.lines, board.reset_log.len())
        }
        _ => {
            let p = Product::by_id(id).expect("CortexSim board");
            let options = ProductOptions {
                pms_control: true,
                filter_tag: true,
                ..Default::default()
            };
            let mut board = ProductBoard::from_transfer(p, &bytes, options).expect("transfer");
            configure_host(&mut board.mcu, &mut board.host);
            assert!(board.run_ms(8000) == Stop::Reached);
            check_accesses(&board.mcu, product.board);
            unchanged(
                &board.mcu,
                p.load,
                p.payload(&bytes).expect("transfer payload"),
            );
            (board.host.lines, board.reset_log.len())
        }
    };
    assert_eq!(resets, 0);
    let identity = format!("model {}", product.model_line);
    let mut messages = lines.iter().map(|(_, text)| text.as_str());
    assert!(messages.any(|line| line == identity), "{id} model");
    assert!(
        messages.any(|line| line
            .strip_prefix("mcu_version ")
            .is_some_and(
                |version| version.len() == 4 && version.bytes().all(|b| b.is_ascii_digit())
            )),
        "{id} version after model"
    );
    assert!(
        messages.any(|line| line == "get_down"),
        "{id} poll after version"
    );
}

macro_rules! stock_images {
    ($($id:ident => $model:ident),*) => {$(
        #[test]
        #[ignore = "requires a local stock image"]
        fn $id(){boot(Model::$model)}
    )*};
}
stock_images! { mb3 => Mb3, meb1 => Meb1, mb5 => Mb5, vb4 => Vb4, za1 => Za1 }
