// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
use super::*;
use slot_image::crc;
use std::collections::HashSet;

#[test]
fn no_pin_has_two_uses() {
    for p in PRODUCTS {
        let mut pins = p.panel_pins();
        pins.extend(
            [
                p.reader_reset,
                p.fan_clock,
                p.fan_fg,
                p.fan_brake,
                p.particle_control,
                p.buzzer,
                p.strike,
            ]
            .iter()
            .filter(|&&x| x != NONE),
        );
        pins.extend(p.held.iter().map(|h| h.0));
        pins.extend(
            [&p.guard]
                .into_iter()
                .chain(&p.lid)
                .chain(&p.touch)
                .chain(p.indicators),
        );
        pins.extend(p.keys.iter().map(|k| k.0));
        let n = pins.len();
        assert_eq!(
            pins.into_iter().collect::<HashSet<_>>().len(),
            n,
            "{}",
            p.id
        );
    }
}

#[test]
fn a_watchdog_reset_keeps_its_cause_on_both_families() {
    for why in ["IWDG", "FWDGT"] {
        assert_eq!(cause_flag(why), CSR_IWDGRSTF);
    }
    assert_eq!(cause_flag("SYSRESETREQ"), CSR_SFTRSTF);
}

#[test]
fn the_timer_pins_exist_on_the_chip() {
    for p in PRODUCTS {
        for pin in p.indicators.iter().chain([&p.fan_clock, &p.buzzer]) {
            assert!(
                p.chip.timer_pins.iter().any(|t| (t.port, t.pin) == *pin),
                "{} {pin:?}",
                p.id
            );
        }
    }
}

#[test]
fn a_transfer_is_unwrapped_only_with_good_checksums() {
    // Header layout.
    let program = [7u8; 24];
    let mut f = crc(&program).to_le_bytes().to_vec();
    f.extend(24u32.to_le_bytes());
    f.extend(program);
    f.extend(crc(&f).to_le_bytes());
    assert_eq!(MEB1.payload(&f).unwrap(), program);
    assert!(MB5A.payload(&f).is_err());
    f[10] ^= 1;
    assert!(MEB1.payload(&f).is_err());
    // The same with the header counted and written too.
    let mut f = crc(&program).to_le_bytes().to_vec();
    f.extend(32u32.to_le_bytes());
    f.extend(program);
    f.extend(crc(&f).to_le_bytes());
    assert_eq!(MB5A.payload(&f).unwrap(), &f[..32]);
    assert!(MEB1.payload(&f).is_err());
    // Padded layout: XOR of an even number of equal bytes is 0.
    let mut f = vec![0xFF; 227_324];
    f.extend([(227_324u32 * 0xFF) as u8, 0]);
    f.extend(crc(&f).to_le_bytes());
    assert_eq!(MB5.payload(&f).unwrap().len(), 227_324);
    assert!(ZA1.payload(&f).is_err());
}

#[test]
fn the_checksum_is_the_plain_reflected_one() {
    // CRC-32 without initial value and final inversion of one byte is
    // its table entry.
    assert_eq!(crc(&[0x01]), 0x7707_3096);
}
