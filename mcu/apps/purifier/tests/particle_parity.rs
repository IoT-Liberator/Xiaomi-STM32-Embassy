//! Identical UART input must reach control unchanged by the radio dialect.
use drv_pms::{Kind, Reading, encode};
use external_air::Channel;
use product_inputs::Model::{Mb3, Mb5, Meb1, Vb4, Za1};
use purifier::PolledInputs;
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
        let mut inputs = PolledInputs::new(false);
        for model in [Mb3, Meb1, Mb5, Vb4, Za1] {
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
