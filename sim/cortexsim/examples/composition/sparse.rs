//! Exercise both independent sparse record formats on the same buffered
//! controller and OLED. No RFID identity participates in these records.
use super::{ask, boot, factory::Layout, run};

/// Literal addresses and bitwise CRC keep the expected EEPROM independent
/// of the firmware codec.
fn record(image: &mut [u8], at: usize, payload: &[u8]) {
    let mut crc = 0u16;
    for &byte in payload {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    let end = at + payload.len();
    image[at..end].copy_from_slice(payload);
    image[end..end + 2].copy_from_slice(&crc.to_le_bytes());
}

fn fixture(layout: Layout) -> Vec<u8> {
    let mut ee = vec![0xa5; 8192];
    match layout {
        Layout::Direct => {
            record(&mut ee, 0x20, &[0]);
            record(&mut ee, 0x60, &[1]);
            record(&mut ee, 0xa0, &[2]);
            record(&mut ee, 0xe0, &2880u32.to_le_bytes());
            record(&mut ee, 0x100, &937u16.to_le_bytes());
        }
        Layout::Indexed => {
            ee[0x0b..0x0d].copy_from_slice(&[2, 0]);
            ee[0x0d..0x11].copy_from_slice(&172_800u32.to_le_bytes());
            ee[0x11..0x13].copy_from_slice(&[1, 4]);
            ee[0x15] = 0;
            ee[0x18] = 2;
        }
    }
    ee
}

pub(super) fn check(image: &str, elf: &str, layout: Layout) {
    let mut expected = fixture(layout);
    let mut board = boot(image, elf, expected.clone(), Some(layout));
    assert!(board.rfid.is_none());
    run(&mut board, 4500);
    assert_eq!(
        ask(&mut board, "get_properties 2 1 2 4 6 1"),
        "result 2 1 0 false 2 4 0 2 6 1 0 false"
    );
    assert_eq!(
        board.ee.borrow().image(),
        expected.as_slice(),
        "boot wrote the sparse image"
    );
    let (get, reply) = match layout {
        Layout::Direct => {
            assert_eq!(
                ask(&mut board, "get_properties 4 3 9 3"),
                "result 4 3 0 48 9 3 0 937"
            );
            assert_eq!(ask(&mut board, "set_properties 9 3 1111"), "result 9 3 0");
            record(&mut expected, 0x100, &1111u16.to_le_bytes());
            record(&mut expected, 0x20, &[1]);
            ("get_properties 4 3 9 3", "result 4 3 0 48 9 3 0 1111")
        }
        Layout::Indexed => {
            assert_eq!(
                ask(&mut board, "get_properties 4 3 9 11 14 1"),
                "result 4 3 0 2 9 11 0 4 14 1 0 2"
            );
            assert_eq!(
                ask(&mut board, "set_properties 9 11 8 14 1 1"),
                "result 9 11 0 14 1 0"
            );
            expected[0x12] = 8;
            expected[0x18] = 1;
            expected[0x0c] = 1;
            (
                "get_properties 4 3 9 11 14 1",
                "result 4 3 0 2 9 11 0 8 14 1 0 1",
            )
        }
    };
    assert_eq!(ask(&mut board, "set_properties 6 1 true"), "result 6 1 0");
    run(&mut board, 2_000);
    let saved = board.ee.borrow().image().to_vec();
    assert_eq!(saved, expected, "only the requested fields may change");
    drop(board);
    let mut board = boot(image, elf, saved, Some(layout));
    run(&mut board, 4500);
    assert_eq!(
        ask(&mut board, "get_properties 2 1 6 1"),
        "result 2 1 0 false 6 1 0 true"
    );
    assert_eq!(ask(&mut board, get), reply);
    assert_eq!(ask(&mut board, "set_properties 2 1 true"), "result 2 1 0");
    run(&mut board, 3_000);
    assert!(board.fan.borrow().clock_hz() > 0);
    board.set_guard(true);
    run(&mut board, 25);
    assert_eq!(board.fan.borrow().clock_hz(), 0);
    println!("PASS: buffered sparse preferences, wear, cold restart and motor interlock");
}
