//! Exercise the actual control adapters with identical calibrated inputs.
use super::{Appliance, Numeric, Polling};
use crate::{DEFAULTS, Feedback};
use purifier_boards::fixtures::RMB1;
use purifier_core::{Controller, Mode, Settings};

fn paired() -> (Appliance, Appliance<Numeric>, Polling) {
    let settings = Settings {
        power: true,
        mode: Mode::Auto,
        ..DEFAULTS
    };
    let mut buffered = Appliance::new(
        purifier_profiles::Model::Meb1.expect_buffered(),
        Default::default(),
        0,
    );
    buffered.restore(Some(settings));
    buffered.ctl =
        Controller::for_profile(settings, RMB1.speeds, RMB1.brightness_max().unwrap()).unwrap();
    let mut polled = Appliance::with_segments(&RMB1);
    polled.ctl = buffered.ctl.clone();
    (buffered, polled, Polling::new(false))
}

fn h42(pm25: u16) -> [u8; 32] {
    let mut packet = [0; 32];
    packet[..4].copy_from_slice(&[0x42, 0x4d, 0, 28]);
    packet[6..8].copy_from_slice(&pm25.to_be_bytes());
    packet[12..14].copy_from_slice(&pm25.to_be_bytes());
    let checksum: u16 = packet[..30].iter().map(|&byte| u16::from(byte)).sum();
    packet[30..].copy_from_slice(&checksum.to_be_bytes());
    packet
}

#[test]
fn adapters_share_auto_ramp_and_interlock_decisions() {
    let (mut buffered, mut polled, mut loop_io) = paired();
    let mut first = None;
    let mut climbed = false;
    for now in (0..=6000).step_by(100) {
        if now % 1000 == 0 {
            let frame = h42(100);
            buffered.particle_batch(now, &frame);
            for byte in frame {
                loop_io.sample_particles(&mut polled, now, Some(byte));
            }
        }
        let backoff = (4100..4500).contains(&now);
        let open = now == 5600;
        let mut feedback = Feedback::default();
        feedback.supervisor.now.stall_backoff = backoff;
        polled.io.motor.backoff = backoff;
        polled.contact(open);
        let expected = buffered.control(now, u8::from(open), feedback);
        let actual = polled.demand_rpm(now, &mut loop_io, true);
        assert_eq!(actual, expected.speed, "at {now} ms");
        if now == 0 {
            assert!(expected.snapshot.pm25.is_some_and(|pm| pm > 0));
            assert_eq!(
                expected.snapshot.pm25,
                polled.io.sensors.pm.map(|(_, pm)| pm)
            );
            assert!(actual.is_some());
            first = actual;
        }
        if now < 4100 && actual > first {
            climbed = true;
        }
        if backoff || now >= 5600 {
            assert!(actual.is_none());
        }
    }
    assert!(climbed, "the trace must exercise a changing demand");
}

#[test]
fn pending_settings_gate_drive_but_preserve_live_power() {
    let (mut buffered, mut polled, mut loop_io) = paired();
    buffered.io.settled = false;
    polled.power(false);
    assert_eq!(polled.demand_rpm(0, &mut loop_io, false), None);
    polled.power(true);
    assert_eq!(buffered.control(0, 0, Feedback::default()).speed, None);
    assert_eq!(polled.demand_rpm(0, &mut loop_io, false), None);
    assert!(polled.settings().power);
    buffered.restore(None);
    assert_eq!(
        buffered.control(100, 0, Feedback::default()).speed,
        polled.demand_rpm(100, &mut loop_io, true)
    );
}
