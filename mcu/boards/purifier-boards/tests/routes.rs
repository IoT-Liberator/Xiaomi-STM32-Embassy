//! Register and pin assignments expected independently of profile construction.

use purifier_boards::KeyLayout;
use purifier_boards::{
    MB4, MB4A,
    Pin::{Pa, Pb, Pf},
    RMB1,
};
use purifier_profiles::segmented::PropertyLayout;

#[test]
fn the_two_3c_revisions_exchange_keys() {
    for (board, layout, keys) in [
        (MB4, KeyLayout::Combined, [Pb(14), Pb(13)]),
        (MB4A, KeyLayout::ModeWithLock, [Pb(13), Pb(14)]),
    ] {
        assert_eq!(board.key_layout, layout);
        assert_eq!(board.protocol.properties, PropertyLayout::DirectRpm);
        assert_eq!(board.pins.keys, keys);
        assert_eq!(
            (
                board.pins.radio_uart.instance,
                board.pins.radio_uart.tx,
                board.pins.radio_uart.rx,
                board.pins.radio_uart.alternate_function
            ),
            (1, Pb(6), Pb(7), 0)
        );
        assert_eq!(
            (
                board.pins.pms_uart.instance,
                board.pins.pms_uart.tx,
                board.pins.pms_uart.rx
            ),
            (2, Pa(2), Pa(3))
        );
        assert_eq!(
            (
                board.pins.eeprom.scl,
                board.pins.eeprom.sda,
                board.pins.eeprom.peripheral
            ),
            (Pb(10), Pb(11), Some((2, 1)))
        );
        assert_eq!(board.pins.climate, None);
        assert_eq!(
            (
                board.pins.fan_clock.pin,
                board.pins.fan_clock.timer,
                board.pins.fan_clock.channel,
                board.pins.fg
            ),
            (Pb(0), 3, 3, Pa(5))
        );
        assert_eq!((board.pins.door, board.pins.buzzer.pin), (Pb(12), Pa(7)));
        assert_eq!(
            (
                board.pins.panel.clock,
                board.pins.panel.data,
                board.pins.panel.strobe
            ),
            (Pb(8), Pb(9), None)
        );
    }
}

#[test]
fn four_lite_separates_storage_and_climate() {
    let board = RMB1;
    assert_eq!(board.key_layout, KeyLayout::ModeWithWake);
    assert_eq!(board.protocol.properties, PropertyLayout::Indexed);
    assert_eq!(board.pins.keys, [Pb(14), Pb(15)]);
    assert_eq!(
        (
            board.pins.radio_uart.instance,
            board.pins.radio_uart.tx,
            board.pins.radio_uart.rx
        ),
        (2, Pa(2), Pa(3))
    );
    assert_eq!(
        (
            board.pins.pms_uart.instance,
            board.pins.pms_uart.tx,
            board.pins.pms_uart.rx
        ),
        (1, Pa(9), Pa(10))
    );
    assert_eq!(
        (
            board.pins.eeprom.scl,
            board.pins.eeprom.sda,
            board.pins.eeprom.peripheral
        ),
        (Pb(8), Pb(9), Some((1, 1)))
    );
    let climate = board.pins.climate.unwrap();
    assert_eq!(
        (climate.scl, climate.sda, climate.address),
        (Pf(6), Pf(7), 0x44)
    );
    assert_eq!(
        (
            board.pins.fan_clock.pin,
            board.pins.fan_clock.timer,
            board.pins.fan_clock.channel,
            board.pins.fg
        ),
        (Pa(4), 14, 1, Pa(6))
    );
    assert_eq!(
        (
            board.pins.door,
            board.pins.buzzer.pin,
            board.pins.normal_boot_high
        ),
        (Pb(4), Pb(1), Some(Pa(11)))
    );
    assert_eq!(
        (
            board.pins.panel.clock,
            board.pins.panel.data,
            board.pins.panel.strobe
        ),
        (Pb(7), Pb(11), Some(Pb(10)))
    );
}

#[test]
fn no_active_signal_shares_a_pad() {
    for b in [MB4, MB4A, RMB1] {
        assert_eq!(
            (b.pins.radio_uart.baud, b.pins.pms_uart.baud),
            (115_200, 9600)
        );
        assert_eq!(b.pins.eeprom.addresses, &[0x50]);
        let mut pins = vec![
            b.pins.radio_uart.tx,
            b.pins.radio_uart.rx,
            b.pins.pms_uart.tx,
            b.pins.pms_uart.rx,
            b.pins.eeprom.scl,
            b.pins.eeprom.sda,
            b.pins.panel.clock,
            b.pins.panel.data,
            b.pins.keys[0],
            b.pins.keys[1],
            b.pins.door,
            b.pins.fg,
            b.pins.fan_clock.pin,
            b.pins.buzzer.pin,
        ];
        pins.extend(b.pins.panel.strobe);
        pins.extend(b.pins.particle_enable);
        pins.extend(b.pins.held_low);
        pins.extend(b.pins.normal_boot_high);
        if let Some(c) = b.pins.climate {
            pins.extend([c.scl, c.sda]);
        }
        for (i, pin) in pins.iter().enumerate() {
            assert!(!pins[..i].contains(pin), "{} {pin:?}", b.protocol.radio_id);
        }
    }
}
