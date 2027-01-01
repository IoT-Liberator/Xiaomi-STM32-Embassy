//! A radio boot step can regress while the MCU continues to run the appliance.
//! Exercise the lamp command that the board consumes, including the key channels.
use super::radio::{OLED, Radio};
use link_service::LINE_OUT;
use purifier::Feedback;
use purifier_core::Request;
use purifier_profiles::Model;

fn notify(host: &mut Radio, step: u8) -> [u8; 5] {
    let mut buffer = [0; LINE_OUT];
    for _ in 0..100 {
        host.now += 20;
        let settings = host.app.settings();
        let line = host
            .app
            .link_mut()
            .poll_tx(host.now, settings, host.snap, &mut buffer);
        match line {
            Some(b"get_down\r") => {
                let message = format!("down MIIO_net_change updating {step}\r");
                host.app.receive(host.now, message.as_bytes());
                let result = host.app.control(host.now, 0, Feedback::default());
                host.snap = result.snapshot;
                assert_eq!(host.app.settings(), settings);
                assert_eq!(host.app.link().update_progress().last(), Some(step));
                return result.outputs.lights;
            }
            Some(_) => host.app.receive(host.now, b"ok\r"),
            None => {}
        }
    }
    panic!("no radio poll");
}

#[test]
fn a_backward_boot_step_changes_only_the_air_lamps() {
    for model in OLED {
        let mut host = Radio::new(model);
        let red = match model.model() {
            Model::Mb3 => [0, 0, 10],
            Model::Meb1 => [0, 100, 0],
            Model::Mb5 | Model::Vb4 => [0, 7, 0],
            Model::Za1 => [0, 0, 30],
            Model::Mb4 | Model::Mb4a | Model::Rmb1 => unreachable!(),
        };
        for brightness in [2, 1, 0] {
            host.app
                .controller_mut()
                .apply(Request::SetBrightness(brightness))
                .unwrap();
            let idle = notify(&mut host, 0);
            assert_eq!(notify(&mut host, 99), idle);
            let alert = notify(&mut host, 51);
            assert_eq!(host.app.link().update_progress().shown(), Some(99));
            assert_eq!(&alert[..3], &red, "{model:?}");
            assert_eq!(&alert[3..], &idle[3..], "{model:?}");
            assert_eq!(notify(&mut host, 99), alert);
            assert_eq!(notify(&mut host, 100), idle);
            assert_eq!(notify(&mut host, 90), idle);
            assert_eq!(notify(&mut host, 60), alert);
            assert_eq!(notify(&mut host, 0), idle);
        }
    }
}
