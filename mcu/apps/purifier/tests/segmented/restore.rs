//! Compare every possible raw value at each mapped offset with the board's
//! numeric writer. All other records stay valid, including the filter.
use super::*;
use core::task::Poll;
use miot_session::Value;
use purifier_core::xmodem::crc;
use purifier_storage::sparse::{Port, Preference, Records};

struct Boot {
    image: [u8; 260],
    unit: Appliance<Numeric>,
    restored: usize,
    filter: Option<u32>,
}

fn numeric(property: (u16, u16), raw: u16) -> Value {
    match (property, raw) {
        ((6 | 8, 1), 0 | 1) => Bool(raw == 1),
        _ => Int(raw.into()),
    }
}

impl Port for Boot {
    const FILTER_SPLIT: Option<usize> = None;
    fn read(&mut self, address: u16, bytes: &mut [u8]) -> Poll<bool> {
        bytes.copy_from_slice(&self.image[usize::from(address)..][..bytes.len()]);
        Poll::Ready(true)
    }
    fn program(&mut self, _: u16, _: &[u8]) -> Poll<bool> {
        panic!("boot must not write")
    }
    fn restore_filter(&mut self, seconds: u32) {
        self.filter = Some(seconds);
    }
    fn filter_checkpoint(&mut self, _: u32) -> Option<u32> {
        unreachable!("no tracking before restore")
    }
    fn can_restore(&self, preference: Preference) -> bool {
        self.unit.can_restore_preference(preference)
    }
    fn restore(&mut self, preference: Preference, raw: u16) -> bool {
        assert!(
            self.unit.apply_preference(preference, raw),
            "rejected {preference:?} = {raw} after {} fields",
            self.restored
        );
        assert_eq!(self.unit.preference(preference), Some(raw));
        self.restored += 1;
        true
    }
    fn requested(&self, _: Preference) -> Option<u16> {
        unreachable!("no tracking before restore")
    }
}

fn exercise(board: &'static BoardProfile, fields: &[(usize, (u16, u16))]) {
    let mut image = [0; 260];
    // Valid direct speed with CRC-16/XMODEM or indexed temperature unit.
    image[256..].copy_from_slice(&[105, 6, 116, 209]);
    image[24] = 2;
    let initial = Appliance::with_segments(board);
    for &(offset, (s, p)) in fields {
        let width = if offset == 256 { 2 } else { 1 };
        let largest = if width == 2 {
            u16::MAX
        } else {
            u16::from(u8::MAX)
        };
        for raw in 0..=largest {
            let mut boot = Boot {
                image,
                unit: initial.clone(),
                restored: 0,
                filter: None,
            };
            let (payload, tail) = boot.image[offset..].split_at_mut(width);
            payload.copy_from_slice(&raw.to_le_bytes()[..width]);
            if offset >= 32 {
                tail[..2].copy_from_slice(&crc(payload).to_le_bytes());
            }
            let mut records = Records::new(board.storage);
            // Two passes over filter and preferences, then one restore.
            for _ in 0..2 * (fields.len() + 1) {
                records.step(&mut boot);
                if records.faulted() {
                    break;
                }
            }
            let accepted = initial
                .clone()
                .write_numeric(s, p, numeric((s, p), raw))
                .is_ok();
            let restored = !records.faulted() && records.step(&mut boot);
            assert_eq!(restored, accepted, "{s}:{p} = {raw}");
            if restored {
                assert_eq!(boot.restored, fields.len());
                assert_eq!(boot.unit.read_numeric(s, p), Ok(numeric((s, p), raw)));
            } else {
                assert!(records.faulted(), "unexpected {s}:{p} = {raw}");
                assert_eq!(boot.restored, 0);
                assert_eq!(boot.unit.settings(), initial.settings());
            }
            assert_eq!(boot.filter, Some(0));
            assert!(!boot.unit.settings().power);
        }
    }
}

#[test]
fn every_verified_preference_is_accepted_by_the_numeric_writer() {
    for profile in [&MB4, &MB4A] {
        exercise(
            profile,
            &[(32, (6, 1)), (96, (7, 2)), (160, (2, 4)), (256, (9, 3))],
        );
    }
    exercise(
        &RMB1,
        &[
            (11, (2, 4)),
            (12, (6, 1)),
            (17, (13, 2)),
            (18, (9, 11)),
            (21, (8, 1)),
            (24, (14, 1)),
        ],
    );
}

#[test]
fn the_same_sparse_image_restores_even_with_the_other_radio_map() {
    use purifier_profiles::numeric;
    static CRC: BoardProfile = BoardProfile {
        protocol: &numeric::RMB1,
        ..MB4
    };
    static BYTES: BoardProfile = BoardProfile {
        protocol: &numeric::MB4,
        ..RMB1
    };

    for (board, fields, favorite, expected, brightness) in [
        (&CRC, 4, Preference::FavoriteRpm, 1641, 6),
        (&BYTES, 6, Preference::FavoriteLevel, 7, 1),
    ] {
        let mut boot = Boot {
            image: [0; 260],
            unit: Appliance::with_segments(board),
            restored: 0,
            filter: None,
        };
        boot.image[96..99].copy_from_slice(&[6, 198, 96]);
        boot.image[256..].copy_from_slice(&[105, 6, 116, 209]);
        boot.image[17] = 1;
        boot.image[18] = 7;
        boot.image[24] = 2;
        let mut records = Records::new(board.storage);
        for _ in 0..2 * (fields + 1) {
            assert!(!records.step(&mut boot));
        }
        assert!(records.step(&mut boot));
        assert_eq!(boot.restored, fields);
        assert_eq!(boot.unit.preference(favorite), Some(expected));
        assert_eq!(
            boot.unit.preference(Preference::Brightness),
            Some(brightness)
        );
        assert!(!boot.unit.settings().power);
    }
}
