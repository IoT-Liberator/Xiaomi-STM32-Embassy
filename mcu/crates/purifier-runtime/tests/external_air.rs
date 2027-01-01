//! Exercise source ownership through the control cycle and motor ramp.
use external_air::{Channel, Observation, Sources, Value};
use link_service::{HostLink, Identity};
use purifier_core::{
    Controller, Mode, Settings,
    freshness::{PM_STALE_MS, TH_STALE_MS},
};
const MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(purifier_profiles::Model::Mb5.expect_buffered());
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
        purifier_core::BRIGHTNESS_MAX,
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
fn cached_and_event_driven_cycles_retire_a_source_between_ramp_ticks() {
    use external_air::AirControl;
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
            let sources = AirControl {
                sources: link.air.as_mut(),
                update_hold: false,
                sources_retired: false,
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

/// A cooperative loop may revisit the same sample on each poll. Compare
/// the exact demand trace with the event-driven path on identical hardware.
#[test]
fn polling_and_event_delivery_share_the_entire_ramp_and_interlock_trace() {
    use external_air::AirControl;
    use purifier_runtime::{Cycle, Demand};
    fn trace(reuse: bool) -> Vec<(Option<purifier_core::profile::Rpm>, u16)> {
        let (_, mut ctl, mut link) = setup();
        report(&mut link, 180, 4001);
        let mut cycle = Cycle::new(0);
        let mut published = Demand::default();
        let mut readings = Vec::new();
        for now in (0..=7000).step_by(5) {
            let open = (5200..5300).contains(&now);
            let fresh = now % 1000 == 0;
            if fresh || !reuse || now == 5300 {
                published.invalidate();
            }
            let mut sample = input(now, Some(12));
            sample.pm = Some((now / 1000 * 1000, 12));
            sample.supervisor.seen.door_open = open;
            let rpm = cycle.step(
                sample,
                purifier_core::profile::AirSample {
                    pm25: Some(12),
                    coarse: None,
                },
                &mut ctl,
                AirControl {
                    sources: link.air.as_mut(),
                    update_hold: false,
                    sources_retired: false,
                },
                &mut published,
            );
            if open {
                assert_eq!(rpm, None);
            }
            readings.push((rpm, published.telemetry.curve_target));
        }
        readings
    }
    let events = trace(false);
    assert!(events.iter().any(|(rpm, _)| rpm.is_some()));
    assert_eq!(events, trace(true));
}

#[test]
fn link_retirement_is_visible_before_the_next_cached_ramp_tick() {
    use link_service::AirSession;
    use purifier_core::profile::AirSample;
    use purifier_runtime::{Cycle, Demand};

    for update_hold in [false, true] {
        let (_, mut ctl, mut link) = setup();
        let mut session = AirSession::default();
        let mut reset = [0; 48];
        reset[..4].copy_from_slice(&1u32.to_le_bytes());
        reset[4..8].copy_from_slice(&1u32.to_le_bytes());
        let sources = link.air.as_mut().unwrap();
        assert_eq!(session.write(sources, 0, 53, reset, Some(9), false), 0);
        sources
            .register(1, "Outside", Channel::Pm25.mask())
            .unwrap();
        sources.set_enabled(true);
        report(&mut link, 36, 10_000);

        let mut cycle = Cycle::new(0);
        let mut demand = Demand::default();
        let local = AirSample {
            pm25: Some(35),
            coarse: None,
        };
        for now in (0..=4000).step_by(100) {
            let air = session.control_sources(true, false, link.air.as_mut());
            assert!(
                cycle
                    .step(input(now, Some(35)), local, &mut ctl, air, &mut demand)
                    .is_some()
            );
        }
        assert_eq!(demand.telemetry.curve_target, 1313);
        let air = session.control_sources(update_hold, update_hold, link.air.as_mut());
        assert!(air.sources_retired);

        let rpm = cycle.step(input(4001, Some(35)), local, &mut ctl, air, &mut demand);
        if update_hold {
            assert_eq!(rpm, None);
            assert_eq!(demand.telemetry.curve_target, 0);
        } else {
            assert!(rpm.is_some());
            assert_eq!(demand.telemetry.curve_target, 1307);
        }
        let sources = link.air.as_ref().unwrap();
        assert_eq!(sources.slot(0), None);
        assert!(
            sources
                .dominant()
                .is_none_or(|winner| winner.id == external_air::LOCAL)
        );
    }
}
