//! Exercise source ownership through the control cycle and motor ramp.
use drv_pms::{CoarseIndex, Kind, Reading};
use external_air::{Channel, Observation, Sources, Value};
use link_service::{HostLink, Identity};
use purifier_core::{
    Controller, Mode, Settings,
    freshness::{PM_STALE_MS, TH_STALE_MS},
};
use purifier_profiles::wire::MB5;
use purifier_runtime::{BufferedInputs, Inputs};

fn setup() -> (BufferedInputs, Controller, HostLink) {
    let cycle = BufferedInputs::new(0, PM_STALE_MS, TH_STALE_MS);
    let ctl = Controller::for_profile(
        Settings {
            power: true,
            mode: Mode::Auto,
            ..Settings::FACTORY
        },
        MB5.speeds,
    )
    .unwrap();
    let mut link = HostLink::new(Identity::default(), 0, MB5.model);
    let mut sources = Sources::new();
    sources.register(1, "Outside", 0x05).unwrap();
    sources.set_enabled(true);
    link.air = Some(sources);
    (cycle, ctl, link)
}

fn report(link: &mut HostLink, fine: i32, remaining_ms: u32) {
    let mut values = [None; 6];
    values[0] = Some(Value::Valid(fine));
    link.air
        .as_mut()
        .unwrap()
        .observe(
            0,
            Observation {
                id: 1,
                seq: 0,
                age_ms: 6,
                remaining_ms,
                values,
            },
        )
        .unwrap();
}

fn input(now_ms: u64, local: Option<u16>) -> Inputs {
    Inputs {
        now_ms,
        nv_handed_over: true,
        pm: local.map(|v| (now_ms, v)),
        ..Inputs::default()
    }
}

#[test]
fn expiration_and_revocation_retire_the_old_target_without_restarting_the_ramp() {
    for cancel in [0, 1, 2] {
        let (mut cycle, mut ctl, mut link) = setup();
        report(&mut link, 36, 4001);
        let mut rpm = 0;
        for now in (0..=4000).step_by(100) {
            let effect = cycle.step(input(now, Some(35)), None, &mut ctl, &mut link);
            assert_eq!(effect.air.pm25, Some(35));
            assert_eq!(effect.curve_out.curve_target, 1313);
            rpm = effect.curve_out.ramp_cmd;
        }
        let sources = link.air.as_mut().unwrap();
        let now = match cancel {
            0 => 4001,
            1 => {
                assert!(sources.remove(1));
                4000
            }
            _ => {
                sources.clear_external();
                4000
            }
        };
        // The 6 RPM difference is smaller than the normal dead band.
        let after = cycle.step(input(now, None), None, &mut ctl, &mut link);
        assert_eq!(after.curve_out.curve_target, 1307);
        assert_eq!(after.curve_out.ramp_cmd, rpm);
    }
}

#[test]
fn a_remote_reading_never_feeds_the_local_mean_report_or_fault() {
    let (mut cycle, mut ctl, mut link) = setup();
    report(&mut link, 200, 40_000);
    for now in (0..=35_000).step_by(1000) {
        let effect = cycle.step(input(now, Some(12)), None, &mut ctl, &mut link);
        assert_eq!(effect.air.pm25, Some(12));
        assert_eq!(effect.curve_out.curve_target, 2000);
        if now >= 30_000 {
            assert_eq!(effect.curve_out.pm25_avg_x10, Some(120));
        }
    }
    let held = Inputs {
        pm_held: true,
        ..input(39_999, Some(12))
    };
    let effect = cycle.step(held, None, &mut ctl, &mut link);
    assert_eq!(effect.air.pm25, Some(12));
    assert_eq!(effect.curve_out.curve_target, 2000);
    let effect = cycle.step(input(40_000, None), None, &mut ctl, &mut link);
    assert_eq!(effect.air.pm25, None);
    assert_eq!(effect.curve_out.pm25_avg_x10, None);
    assert!(effect.pm_fault);
    assert_eq!(effect.curve_out.curve_target, 450);
    let sources = link.air.as_ref().unwrap();
    assert_eq!(sources.effective(Channel::Pm25, 40_000), None);
    assert_eq!(sources.dominant(), None);

    let (mut cycle, mut ctl, mut link) = setup();
    report(&mut link, 60, 10_000);
    let missing = cycle.step(input(6000, None), None, &mut ctl, &mut link);
    assert!(missing.pm_fault);
    assert_eq!(missing.air.pm25, None);
    assert!(missing.curve_out.curve_target > 450);
    assert_eq!(link.air.as_ref().unwrap().dominant().unwrap().id, 1);
}

#[test]
fn neither_h44_layout_claims_a_mass_concentration_for_a_cooperating_peer() {
    for (selector, index) in [(0, 8), (1, 39)] {
        let (mut cycle, mut ctl, mut link) = setup();
        let mut words = [0; 13];
        words[1..4].copy_from_slice(&[20, 80, 8]);
        words[12] = selector;
        let frame = Reading::from_words(Kind::H44, words);
        let coarse = CoarseIndex::from_frame(&frame).unwrap();
        assert_eq!(coarse.get(), index);
        let effect = cycle.step(input(0, Some(20)), Some((0, coarse)), &mut ctl, &mut link);
        assert_eq!(effect.air.coarse, Some(u16::from(index)));
        let sources = link.air.as_ref().unwrap();
        assert_eq!(
            sources.reading(0, Channel::Coarse, 1000).valid(),
            Some(i32::from(index))
        );
        assert_eq!(sources.reading(0, Channel::Pm10, 1000).valid(), None);
        assert_eq!(sources.effective(Channel::Pm10, 1000), None);
        assert_eq!(sources.effective(Channel::Coarse, 5000), None);
        assert_eq!(frame.physical_pm10(), None);
        assert_eq!(frame.compatibility_pm10(), Some(80));
    }
}

#[test]
fn cached_and_event_driven_cycles_retire_a_source_between_ramp_ticks() {
    use link_service::ControlSources;
    use purifier_runtime::{Cycle, Demand};
    for reuse in [false, true] {
        let (_, mut ctl, mut link) = setup();
        report(&mut link, 36, 4001);
        let mut cycle = Cycle::new(0);
        let mut published = Demand::default();
        for now in (0..=4000).step_by(100).chain([4001, 4002]) {
            if !reuse {
                published.invalidate();
            }
            let mut sample = input(now, Some(35));
            sample.supervisor.seen.door_open = now == 4002;
            let sources = ControlSources {
                armed: true,
                ..link.control_sources()
            };
            let rpm = cycle.step(
                sample,
                purifier_core::profile::AirSample {
                    pm25: Some(35),
                    coarse: None,
                },
                &mut ctl,
                sources,
                &mut published,
            );
            match now {
                4001 => assert_eq!(published.telemetry.curve_target, 1307),
                4002 => assert!(rpm.is_none(), "a short opening must invalidate demand"),
                _ => assert_eq!(published.telemetry.curve_target, 1313),
            }
        }
    }
}
