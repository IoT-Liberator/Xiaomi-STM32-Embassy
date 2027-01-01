//! Assembly behavior, power-on state and metadata.
use super::*;

const A: u8 = 0;
const B: u8 = 1;
const C: u8 = 2;

#[test]
fn touch_boot_and_model_only_connections_are_explicit() {
    assert_eq!(
        MB3.touch_device,
        Some(TouchDevice::Dedicated {
            bus: 3,
            interrupt: (C, 7)
        })
    );
    assert_eq!(
        MEB1.touch_device,
        Some(TouchDevice::SharedReader {
            bus: 3,
            interrupt: (A, 10)
        })
    );
    assert_eq!(MB3.eeprom_marker, Some(b"smartmi_air_ma4\0".as_slice()));
    assert_eq!(RMB1.held, &[((A, 11), true)]);
    assert!(MB3.loader.unwrap().caller().is_some());
    assert!(MB5A.board.is_none() && MB5A.loader.is_none());
    assert!(MB5A.uart_pins[1].is_none());
    assert_eq!(MB5A.transfer, Transfer::Slot);
    assert_eq!(
        MEB1.treatment_outputs(),
        &[("plasma", (C, 11)), ("uv", (B, 3))]
    );
    assert_eq!(MB5.treatment_outputs(), &[("ionizer", (C, 13))]);
    assert_eq!(VB4.treatment_outputs(), &[("ionizer", (C, 13))]);
    assert!(MB5A.treatment_outputs().is_empty());
}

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

fn reference_crc(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            }
        })
    })
}

fn word_at(image: &mut [u8], offset: usize, value: u32) {
    image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn native_slot_preserves_installed_header_and_rejects_bad_crc_length_and_vectors() {
    // The test uses an independent CRC and literal 3H native offsets.
    let mut image = vec![0xff; 8192];
    word_at(&mut image, 4, 8192);
    word_at(&mut image, 512, 0x2003_fff0);
    word_at(&mut image, 516, 0x0800_c209);
    let crc = reference_crc(&image[8..]);
    word_at(&mut image, 0, crc);
    assert_eq!(MB3.payload(&image).unwrap(), &image);

    let mut bad = image.clone();
    bad[520] ^= 1;
    assert!(MB3.payload(&bad).unwrap_err().contains("CrcMismatch"));
    word_at(&mut bad, 4, 8188);
    assert!(MB3.payload(&bad).unwrap_err().contains("LengthMismatch"));
    word_at(&mut bad, 4, 8192);
    word_at(&mut bad, 516, 0x0800_c208);
    let crc = reference_crc(&bad[8..]);
    word_at(&mut bad, 0, crc);
    assert!(MB3.payload(&bad).unwrap_err().contains("ResetVector"));
}

#[test]
fn reference_loader_envelopes_keep_distinct_checksum_rules() {
    let mut legacy_slot = vec![0xff; 1024];
    word_at(&mut legacy_slot, 4, 1024);
    let crc = reference_crc(&legacy_slot[8..]);
    word_at(&mut legacy_slot, 0, crc);
    let crc = reference_crc(&legacy_slot);
    legacy_slot.extend(crc.to_le_bytes());
    assert_eq!(MB5A.payload(&legacy_slot).unwrap(), &legacy_slot[..1024]);
    assert!(MB5A.payload(&legacy_slot[..1024]).is_err());
    legacy_slot[600] ^= 1;
    assert!(MB5A.payload(&legacy_slot).is_err());

    let program = [1, 2, 3, 4, 5, 6, 7, 8, 9];
    let mut prefixed = reference_crc(&program).to_le_bytes().to_vec();
    prefixed.extend(9u32.to_le_bytes());
    prefixed.extend(program);
    let crc = reference_crc(&prefixed);
    prefixed.extend(crc.to_le_bytes());
    assert_eq!(MEB1.payload(&prefixed).unwrap(), program);
    let end = prefixed.len() - 4;
    prefixed[0] ^= 1;
    let crc = reference_crc(&prefixed[..end]);
    word_at(&mut prefixed, end, crc);
    assert!(MEB1.payload(&prefixed).is_err());

    let mut padded = vec![0; 56_316];
    padded[42] = 0xfe;
    padded[93] = 0x12;
    padded.extend([0x10, 0xec]);
    let crc = reference_crc(&padded);
    padded.extend(crc.to_le_bytes());
    assert_eq!(MB4.payload(&padded).unwrap(), &padded[..56_316]);
    for offset in [56_316, 56_317] {
        let mut bad = padded.clone();
        bad[offset] ^= 1;
        let crc = reference_crc(&bad[..56_318]);
        word_at(&mut bad, 56_318, crc);
        assert!(MB4.payload(&bad).is_err(), "offset {offset}");
    }
}

/// A synthetic wiring edit must change the attached responder, not just
/// the route shown in a report. The chosen address is a fixture, not a SKU.
#[test]
fn moved_reader_uses_its_own_controller_and_address() {
    use crate::assembly::{ProductBoard, ProductOptions};
    use bus_config::{I2cBus, I2cDevice};
    use cortexsim_core::f4::I2cRef;
    use purifier_profiles::{
        devices::{EEPROM, RFID, SHT3X, TOUCH},
        Model,
    };
    use std::rc::Rc;
    const SOURCE: &purifier_profiles::Product = Model::Mb3.product();
    static WIRING: PhysicalBoard = PhysicalBoard {
        buses: bus_config::Buses {
            i2c: &[
                I2cBus::standard(1, &[EEPROM, SHT3X]),
                I2cBus::standard(
                    3,
                    &[
                        TOUCH,
                        I2cDevice {
                            name: "replacement reader",
                            address: 0x2a,
                            ..RFID
                        },
                    ],
                ),
            ],
            ..SOURCE.board.buses
        },
        ..*SOURCE.board
    };
    static PRODUCT: purifier_profiles::Product = purifier_profiles::Product {
        board: &WIRING,
        ..*SOURCE
    };
    static OUTPUTS: declarations::Outputs = declarations::Outputs::new(&PRODUCT);
    static WIRED: Product = declarations::resolve(&PRODUCT, &OUTPUTS);

    for (p, reader_bus, reader_address) in [(&MB3, 1, 0x28), (&WIRED, 3, 0x2a)] {
        let start = p.vectors;
        let mut bytes = vec![0xff; (start - p.load) as usize];
        bytes.extend(0x2000_1000u32.to_le_bytes());
        bytes.extend((start + 9).to_le_bytes());
        bytes.extend(0xe7feu16.to_le_bytes());
        let board = ProductBoard::from_payload(p, &bytes, ProductOptions::streaming()).unwrap();
        let buses = board.mcu.sys.p.f4.i2c_devs.borrow();
        let attached = |bus: usize, address: u8, device: I2cRef| {
            assert_eq!(
                buses
                    .iter()
                    .flatten()
                    .filter(|(_, peer)| Rc::ptr_eq(peer, &device))
                    .count(),
                1
            );
            assert!(buses[bus]
                .iter()
                .any(|(a, peer)| *a == address && Rc::ptr_eq(peer, &device)));
        };
        attached(
            reader_bus,
            reader_address,
            board.rfid.as_ref().unwrap().clone(),
        );
        attached(1, 0x50, board.ee.clone());
        attached(1, 0x44, board.sht3x.as_ref().unwrap().clone());
        attached(3, 0x10, board.dedicated_touch.as_ref().unwrap().clone());
        assert_eq!(p.uart_pins, MB3.uart_pins);
        assert_eq!(p.panel, MB3.panel);
        assert_eq!(p.fan_clock, MB3.fan_clock);
    }
}

#[test]
fn metadata_tracks_the_device_roles_after_a_controller_swap() {
    use bus_config::I2cBus;
    use purifier_profiles::devices::{EEPROM, RFID, SHT3X, TOUCH};

    const SOURCE: &purifier_profiles::Product = purifier_profiles::Model::Mb3.product();
    static WIRING: PhysicalBoard = PhysicalBoard {
        buses: bus_config::Buses {
            i2c: &[
                I2cBus::standard(3, &[SHT3X, EEPROM]),
                I2cBus::standard(1, &[RFID, TOUCH]),
            ],
            ..SOURCE.board.buses
        },
        ..*SOURCE.board
    };
    static PRODUCT: purifier_profiles::Product = purifier_profiles::Product {
        board: &WIRING,
        ..*SOURCE
    };
    static OUTPUTS: declarations::Outputs = declarations::Outputs::new(&PRODUCT);
    static WIRED: Product = declarations::resolve(&PRODUCT, &OUTPUTS);

    assert_eq!(PRODUCT.check_bindings(), Ok(()));
    assert_eq!(WIRED.storage, 3);
    assert_eq!(WIRED.climate_bus, 3);
    assert_eq!(
        WIRED.touch_device,
        Some(TouchDevice::Dedicated {
            bus: 1,
            interrupt: (C, 7),
        })
    );
}
