//! Cold boot with synthetic settings from the 0.9.4 writers (d4c6150).
//! Keep offsets and mode bytes independent of the current codec. Running
//! the same test with the recorded 0.9.4 packs verifies the write vectors.
//! Neither the CPU nor the simulated peripherals survive between boots.
use crate::harness::{
    image::{slot_with, transfer_with_tag},
    sim::MiioLink,
};

fn image(len: usize, marker: &[u8; 16], words: &[(usize, u32)]) -> Vec<u8> {
    let mut bytes = vec![0xff; len];
    bytes[0x20..0x30].copy_from_slice(marker);
    for &(at, value) in words {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn verify(link: &mut impl MiioLink, expected: &[(u32, u32, &str)]) {
    link.establish();
    link.run(4000);
    assert_eq!(link.get(91, 3).parse::<u32>().unwrap() & 32, 0);
    for &(service, field, value) in expected {
        assert_eq!(
            link.get(service, field),
            value,
            "property {service}:{field}"
        );
    }
}

mod mb3 {
    use super::*;
    #[test]
    fn restores_calibrated_manual_speed_and_preserves_saved_power() {
        for power in [0, 1] {
            let bytes = image(
                8192,
                b"smartmi_air_ma4\0",
                &[
                    (0x40, 2),
                    (0x44, 0x3cc35aa5),
                    (0x50, 2),
                    (0x1e0, power),
                    (0x1e8, 1),
                    (0x1f4, 60),
                    (0x200, 390),
                    (0x204, 770),
                    (0x208, 1300),
                    (0x20c, 1600),
                    (0x210, 1800),
                    (0x214, 2150),
                    (0x218, 1360),
                    (0x244, 360000),
                    (0x298, 3500),
                    (0x1fe0, 0),
                ],
            );
            let mut s = slot_with(|o| o.eeprom = Some(bytes.clone()));
            verify(
                &mut s,
                &[
                    (2, 2, if power == 1 { "true" } else { "false" }),
                    (2, 5, "3"),
                    (2, 4, "3"),
                    (7, 1, "true"),
                    (5, 1, "false"),
                    (6, 1, "2"),
                    (10, 2, "1800"),
                    (10, 7, "1360"),
                    (10, 10, "6"),
                    (9, 1, "3500"),
                ],
            );
            assert_eq!(
                s.clock(),
                450 * power,
                "custom level 3, not the factory 475 Hz"
            );
            if power == 0 {
                assert_eq!(s.episodes(), 0);
            }
            assert_eq!(s.b.ee.borrow().data_writes, 0);
            assert!(s.b.ee.borrow().image() == bytes);
            s.change(2, 4, "2");
            s.run(1000);
            assert_eq!(
                &s.b.ee.borrow().memory[0x40..0x48],
                &[4, 0, 0, 0, 0xa5, 0x5a, 0xc3, 0x3c]
            );
            s.change(2, 4, "3");
            s.run(1000);
            assert_eq!(&s.b.ee.borrow().memory[0x40..0x48], &bytes[0x40..0x48]);
            assert!(s.b.reset_log.is_empty());
        }
    }
}

mod vb4 {
    use super::*;
    #[test]
    fn restores_the_single_byte_mode_and_preserves_saved_power() {
        for power in [0, 1] {
            let bytes = image(
                0x800,
                b"smartmi_air_va2\0",
                &[
                    (0x40, 0xc35aa503),
                    (0x44, 0),
                    (0x4c, power),
                    (0x54, 1),
                    (0x74, 1280),
                    (0x98, 44),
                    (0xa4, 0),
                    (0xa8, 0),
                    (0xac, 0),
                    (0xc0, 1),
                    (0xc4, 0),
                ],
            );
            let mut s = transfer_with_tag("vb4", |o| o.eeprom = Some(bytes.clone()));
            verify(
                &mut s,
                &[
                    (2, 1, if power == 1 { "true" } else { "false" }),
                    (2, 4, "3"),
                    (9, 9, "3"),
                    (6, 1, "false"),
                    (8, 1, "true"),
                    (9, 2, "1280"),
                    (9, 5, "6"),
                    (9, 10, "44"),
                    (13, 2, "1"),
                    (2, 6, "false"),
                ],
            );
            assert_eq!(s.clock(), 340 * power);
            if power == 0 {
                assert_eq!(s.b.fan.borrow().run_episodes, 0);
            }
            assert_eq!(s.b.ee.borrow().data_writes, 0);
            assert!(s.b.ee.borrow().memory.starts_with(&bytes));
            s.change(9, 9, "2");
            s.run(1000);
            assert_eq!(&s.b.ee.borrow().memory[0x40..0x44], &[4, 0xa5, 0x5a, 0xc3]);
            s.change(9, 9, "3");
            s.run(1000);
            assert_eq!(&s.b.ee.borrow().memory[0x40..0x44], &bytes[0x40..0x44]);
            assert!(s.b.reset_log.is_empty());
        }
    }
}
