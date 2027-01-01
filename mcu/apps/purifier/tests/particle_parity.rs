//! Identical UART input must reach control unchanged by the radio dialect.
use drv_pms::{Kind, Reading, encode};
use external_air::Channel;
const MB3: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb3.expect_buffered();
const MB5: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb5.expect_buffered();
const MEB1: purifier_profiles::BufferedModel = purifier_profiles::Model::Meb1.expect_buffered();
const VB4: purifier_profiles::BufferedModel = purifier_profiles::Model::Vb4.expect_buffered();
const ZA1: purifier_profiles::BufferedModel = purifier_profiles::Model::Za1.expect_buffered();
use purifier::Polling;
use purifier::{Appliance, DEFAULTS};

#[test]
fn the_same_frame_has_one_control_value_across_uart_adapters() {
    for (kind, raw, expected) in [
        (Kind::H42, 1, 1),
        (Kind::H42, 75, 47),
        (Kind::H42, 999, 999),
        (Kind::H43, 0, 0),
        (Kind::H43, 2300, 2300),
        (Kind::H44, 0, 0),
        (Kind::H44, 750, 750),
    ] {
        let frame = encode(Reading::new(kind, raw));
        let mut malformed = frame;
        malformed[2] = 1;
        let sum = malformed[..30].iter().copied().map(u16::from).sum::<u16>();
        malformed[30..].copy_from_slice(&sum.to_be_bytes());
        let mut inputs = Polling::new(false);
        for model in [MB3, MEB1, MB5, VB4, ZA1] {
            let mut app = Appliance::new(model, Default::default(), 0);
            app.restore(Some(DEFAULTS));
            app.particle_batch(10, &malformed);
            assert_eq!(
                app.control(10, 0, Default::default()).snapshot.pm25,
                None,
                "{model:?}"
            );
            app.particle_batch(11, &frame);
            assert_eq!(
                app.control(11, 0, Default::default()).snapshot.pm25,
                Some(expected),
                "{model:?} {kind:?} {raw}"
            );
            let local = app
                .link()
                .air
                .as_ref()
                .unwrap()
                .effective(Channel::Pm25, 11);
            assert_eq!(
                local.map(|v| v.value),
                Some(i32::from(expected)),
                "{model:?}"
            );
        }
        for b in malformed {
            assert_eq!(inputs.particles(10, Some(b)), None);
        }
        for b in frame {
            inputs.particles(11, Some(b));
        }
        assert_eq!(inputs.particles(11, None), Some((11, expected)));
    }
}

#[test]
fn acquisition_publishes_all_local_channels_without_waiting_for_control() {
    let mut app = Appliance::new(MB3, Default::default(), 0);
    app.restore(Some(DEFAULTS));
    let acquired = 17;
    app.particle_batch(acquired, &encode(Reading::new(Kind::H43, 0)));
    let air = app.link().air.as_ref().unwrap();
    assert_eq!(
        air.effective(Channel::Pm25, acquired)
            .map(|sample| sample.value),
        Some(0)
    );
    assert!(air.effective(Channel::Pm1, acquired).is_none());
    assert!(air.effective(Channel::Pm10, acquired).is_none());
    assert!(air.effective(Channel::Coarse, acquired).is_none());

    app.control(acquired + 100, 0, Default::default());
    let air = app.link().air.as_ref().unwrap();
    assert!(air.effective(Channel::Pm25, acquired + 4999).is_some());
    assert!(air.effective(Channel::Pm25, acquired + 5000).is_none());
}

#[test]
fn the_next_frame_replaces_physical_mass_and_coarse_independently() {
    for model in [MB3, MEB1, MB5, VB4, ZA1] {
        let mut app = Appliance::new(model, Default::default(), 0);
        app.restore(Some(DEFAULTS));
        for (index, (kind, words, expected)) in [
            (Kind::H42, [0, 20, 80, 8], [Some(0), Some(80), None]),
            (Kind::H44, [11, 20, 80, 8], [None, None, Some(8)]),
            (Kind::H43, [0, 20, 20, 0], [None, None, None]),
        ]
        .into_iter()
        .enumerate()
        {
            let at = 100 + index as u64;
            let mut raw = [0; 13];
            raw[..4].copy_from_slice(&words);
            app.particle_batch(at, &encode(Reading::from_words(kind, raw)));
            let air = app.link().air.as_ref().unwrap();
            let channels = [Channel::Pm1, Channel::Pm10, Channel::Coarse];
            assert_eq!(
                channels.map(|channel| air.effective(channel, at).map(|sample| sample.value)),
                expected,
                "{model:?} {kind:?}"
            );
            app.control(at, 0, Default::default());
        }
    }
}

#[test]
fn oled_radio_hold_does_not_republish_an_expired_local_observation() {
    for model in [MB5, VB4] {
        let mut app = Appliance::new(model, Default::default(), 0);
        app.restore(Some(DEFAULTS));
        app.controller_mut()
            .apply(purifier_core::Request::SetPower(false))
            .unwrap();
        let mut raw = [0; 13];
        raw[1] = 20;
        raw[3] = 8;
        app.particle_batch(0, &encode(Reading::from_words(Kind::H44, raw)));
        assert_eq!(
            app.control(0, 0, Default::default()).snapshot.pm25,
            Some(20)
        );
        let held = app.control(5000, 0, Default::default()).snapshot;
        assert_eq!(held.pm25, Some(20));
        let air = app.link().air.as_ref().unwrap();
        assert!(air.effective(Channel::Pm25, 5000).is_none());
        assert!(air.effective(Channel::Coarse, 5000).is_none());
    }
}
