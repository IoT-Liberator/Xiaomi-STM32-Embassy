//! Synthetic frames and operating points exercise the production control path.
use drv_pms::{Kind, Reading, encode};
use link_service::{LINE_OUT, Snapshot};
use product_inputs::BufferedModel;
use purifier::{DEFAULTS, Decision, Feedback, Supply, motor, product};
use purifier_core::{
    Door, Drive, Instant, StallState,
    motor::{RpmSupervisor, Safety},
};
use purifier_core::{Mode, Settings, profile::Rpm};
use purifier_profiles::Model;
use std::ops::{Deref, DerefMut};

// Drive the same two production state machines synchronously for replay.
struct ReplayUnit {
    inner: purifier::Appliance,
    safety: RpmSupervisor,
    supply: Supply,
    release: bool,
    model: BufferedModel,
    feedback: Feedback,
    previous: u32,
    meter: purifier_core::RpmMeter,
}

impl Deref for ReplayUnit {
    type Target = purifier::Appliance;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}
impl DerefMut for ReplayUnit {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}
impl ReplayUnit {
    fn new(model: BufferedModel, identity: link_service::Identity, now: u64) -> Self {
        Self {
            inner: purifier::Appliance::new(model, identity, now),
            safety: purifier::supervisor(model),
            supply: Supply::default(),
            release: false,
            model,
            feedback: Feedback::default(),
            previous: 0,
            meter: purifier_core::RpmMeter::new(motor(model).pulses_per_rev),
        }
    }

    fn step(&mut self, ms: u64, contacts: u8, total: u32) -> Decision {
        if let Some(rpm) = self.meter.add(ms, total.wrapping_sub(self.previous)) {
            self.feedback.measured = Some(rpm);
        }
        let mut d = self
            .inner
            .control(ms, contacts, std::mem::take(&mut self.feedback));
        self.safety.request_speed(d.speed);
        let out = self.safety.decide(
            Instant::from_millis(ms),
            purifier_core::Inputs {
                door: if contacts == 0 {
                    Door::Closed
                } else {
                    Door::Open
                },
                tach_pulses: total.wrapping_sub(self.previous),
            },
        );
        self.previous = total;
        d.speed = match out.drive {
            Drive::Stop => None,
            Drive::Run(v) => Some(v),
        };
        if self.model == Model::Meb1.expect_buffered() {
            let ready;
            (d.outputs.rail, self.release, ready) =
                self.supply.step(ms, d.speed.is_some(), contacts != 0);
            d.speed = d.speed.filter(|_| ready);
        }
        self.feedback.applied = d.speed;
        self.feedback.supervisor.now.latched = out.stall == StallState::Latched;
        d
    }
}
fn unit(model: BufferedModel, mode: Mode, favorite_level: u8, fan_level: u8) -> ReplayUnit {
    let mut a = ReplayUnit::new(model, Default::default(), 0);
    a.restore(Some(Settings {
        power: true,
        mode,
        favorite_level,
        fan_level,
        ..DEFAULTS
    }));
    a
}
fn frame(a: &mut ReplayUnit, now: u64, pm: u16, index: u16, flag: u16) {
    let mut fields = [0; 13];
    fields[1] = pm;
    fields[2] = 80;
    fields[3] = index;
    fields[12] = flag;
    for b in encode(Reading::from_words(Kind::H44, fields)) {
        a.particle_byte(now, b);
    }
}
#[test]
fn factory_reset_restores_the_stopped_defaults_on_every_panel() {
    for model in BufferedModel::all() {
        for power in [false, true] {
            let mut app = purifier::Appliance::new(model, Default::default(), 0);
            app.restore(Some(Settings {
                power,
                mode: Mode::Sleep,
                buzzer: false,
                brightness: 0,
                ..DEFAULTS
            }));
            assert_eq!(app.settings().power, power);
            app.factory_reset();
            assert_eq!(app.settings(), DEFAULTS, "{model:?}");
        }
    }
}

#[test]
fn elite_layout_flag_changes_air_band_then_demand() {
    let mut a = unit(Model::Meb1.expect_buffered(), Mode::Auto, 0, 1);
    frame(&mut a, 0, 20, 8, 0);
    let first = a.step(0, 0, 0);
    assert_eq!(first.snapshot.pm25, Some(20));
    // The motor has its supply first.
    assert!(first.speed.is_none() && first.outputs.rail && a.release);
    assert_eq!(
        (a.link().model_state.coarse, a.link().model_state.band),
        (Some(8), Some(0))
    );
    assert_eq!(a.step(300, 0, 0).speed.map(Rpm::get), Some(470));
    frame(&mut a, 301, 20, 8, 1);
    assert_eq!(a.step(301, 0, 0).speed.map(Rpm::get), Some(470));
    assert_eq!(
        (a.link().model_state.coarse, a.link().model_state.band),
        (Some(39), Some(4))
    );
    assert_eq!(settle(&mut a, 20, 8, 1).get(), 1400);
}

// A full upward ramp takes 17.6 s. Keep the sensor and tachometer live throughout.
fn settle(a: &mut ReplayUnit, pm: u16, index: u16, flag: u16) -> Rpm {
    for ms in (600..19_000).step_by(100) {
        frame(a, ms, pm, index, flag);
        a.step(ms, 0, (ms / 5) as u32);
    }
    a.step(19_000, 0, 3800).speed.unwrap()
}

#[test]
fn elite_all_25_motor_commands() {
    let vectors = [
        470, 900, 1150, 1250, 1400, 1700, 470, 470, 600, 700, 800, 900, 1000, 1100, 1200, 1300,
        1400, 1500, 1550, 1600, 1650, 1700, 900, 1150, 1400,
    ];
    for (i, want) in vectors.into_iter().enumerate() {
        let mut a = match i {
            0..=5 => unit(Model::Meb1.expect_buffered(), Mode::Auto, 0, 1),
            6 => unit(Model::Meb1.expect_buffered(), Mode::Sleep, 0, 1),
            7..=21 => unit(
                Model::Meb1.expect_buffered(),
                Mode::Favorite,
                (i - 7) as u8,
                1,
            ),
            _ => unit(
                Model::Meb1.expect_buffered(),
                Mode::Manual,
                0,
                (i - 21) as u8,
            ),
        };
        // The minimum is the no-reading fallback. Elite clamps a live zero to one.
        let pm = [None, Some(20), Some(35), Some(55), Some(100), Some(150)]
            .get(i)
            .copied()
            .flatten();
        if let Some(value) = pm {
            frame(&mut a, 0, value, 1, 0);
        }
        assert!(a.step(0, 0, 0).speed.is_none());
        let first = a.step(300, 0, 0).speed.unwrap();
        let speed = pm.map_or(first, |value| settle(&mut a, value, 1, 0));
        assert_eq!(speed.get(), want);
        let divider = motor(Model::Meb1.expect_buffered())
            .codec
            .divider(speed)
            .unwrap();
        let period = 4_000_000 / u32::from(want);
        assert_eq!(
            (divider.psc, divider.arr, divider.ccr),
            (71, period - 1, period / 2)
        );
    }
}
#[test]
fn fourth_generation_startup_and_maximum_without_tag() {
    for m in [Model::Mb5.expect_buffered(), Model::Vb4.expect_buffered()] {
        let mut a = unit(m, Mode::Favorite, 11, 1);
        assert_eq!(
            a.step(0, 0, 0).speed.map(Rpm::get),
            Some(product(m).speeds.sleep_rpm)
        );
        let maximum = if m == Model::Mb5.expect_buffered() {
            2000
        } else {
            1650
        };
        assert_eq!(
            a.step(499, 0, 100).speed.map(Rpm::get),
            Some(product(m).speeds.sleep_rpm)
        );
        assert_eq!(a.step(500, 0, 100).speed.map(Rpm::get), Some(maximum));
        let run = a.step(1000, 0, 225);
        assert_eq!(
            run.speed.unwrap().get(),
            if m == Model::Mb5.expect_buffered() {
                2000
            } else {
                1650
            }
        );
        assert_eq!(run.snapshot.motor.unwrap().rpm, 900);
        assert!(a.step(1005, 1, 225).speed.is_none());
        assert!(a.step(1010, 0, 225).speed.is_none());
        assert!(a.step(1509, 0, 225).speed.is_none());
        a.controller_mut()
            .apply(purifier_core::Request::SetPower(true))
            .unwrap();
        assert!(a.step(1510, 0, 225).speed.is_some());
        let lid = a.step(1515, 2, 225);
        assert!(lid.speed.is_none());
        assert!(!lid.snapshot.door_open);
        assert!(a.link().model_state.grille_open);
        let both = a.step(1520, 3, 225);
        assert!(both.speed.is_none());
        assert!(both.snapshot.door_open && a.link().model_state.grille_open);
    }
}
#[test]
fn speed_band_tracks_the_target_once_during_a_continuous_ramp() {
    for model in [Model::Mb5.expect_buffered(), Model::Vb4.expect_buffered()] {
        let mut a = unit(model, Mode::Auto, 0, 1);
        for ms in (0..20_000).step_by(100) {
            frame(&mut a, ms, 74, 1, 0);
            let d = a.step(ms, 0, (ms / 5) as u32);
            if ms == 0 {
                assert_eq!(d.speed.unwrap().get(), product(model).speeds.sleep_rpm);
            }
            assert_eq!(a.link().model_state.speed_band, Some(3), "{model:?} {ms}");
        }
    }
}

#[test]
fn every_pair_of_pro_bands_uses_the_worse_reading() {
    for (i, pm) in [10, 21, 36, 56, 101, 151].into_iter().enumerate() {
        for (j, index) in [4, 9, 17, 25, 33, 42].into_iter().enumerate() {
            let mut a = unit(Model::Vb4.expect_buffered(), Mode::Auto, 0, 1);
            frame(&mut a, 0, pm, index, 0);
            a.step(0, 0, 0);
            assert_eq!(a.link().model_state.band, Some(i.max(j) as u8));
            frame(&mut a, 501, pm, index, 0);
            let initial = a.step(501, 0, 100);
            assert_eq!(initial.speed.unwrap().get(), 522);
            assert_eq!(a.link().model_state.band, Some(i.max(j) as u8));
            let fine = [693, 912, 1136, 1229, 1373, 1650][i];
            let floor = [490, 896, 1131, 1226, 1367, 1650][j];
            assert_eq!(
                settle(&mut a, pm, index, 0).get(),
                fine.max(floor),
                "pm={pm}, index={index}"
            );
        }
    }
}
#[test]
fn no_start_before_storage_and_no_zero_as_pwm() {
    for m in BufferedModel::all() {
        let mut a = ReplayUnit::new(m, Default::default(), 0);
        a.controller_mut()
            .apply(purifier_core::Request::SetPower(true))
            .unwrap();
        assert!(a.step(0, 0, 0).speed.is_none());
        a.restore(Some(DEFAULTS));
        assert!(a.step(100, 0, 0).speed.is_none());
    }
}

#[test]
fn filter_identity_never_limits_motor_demand() {
    for model in BufferedModel::all() {
        for (mode, level) in [
            (Mode::Auto, 1),
            (Mode::Manual, 3),
            (Mode::Favorite, 1),
            (Mode::Sleep, 1),
        ] {
            if mode == Mode::Manual && model == Model::Za1.expect_buffered() {
                // The Smartmi panel and radio offer no Manual speed levels.
                continue;
            }
            let mut absent = unit(model, mode, 10, level);
            let mut tagged = unit(model, mode, 10, level);
            assert!(!tagged.tag_read([1; 7], 0));
            for tick in 0..=80 {
                let ms = tick * 500;
                if tick == 70 {
                    tagged.tag_missing();
                }
                if tick == 74 {
                    tagged.tag_read([2; 7], 0);
                }
                for a in [&mut absent, &mut tagged] {
                    frame(a, ms, 200, 60, 0);
                }
                let actual = absent.step(ms, 0, tick as u32 * 100).speed;
                let other = tagged.step(ms, 0, tick as u32 * 100).speed;
                assert_eq!(actual, other, "{model:?} {mode:?} at {ms} ms");
                if tick >= 68 {
                    let rpm = actual.unwrap().get();
                    if mode == Mode::Sleep {
                        assert_eq!(rpm, product(model).speeds.sleep_rpm, "{model:?}");
                    } else {
                        assert!(rpm > 600, "{model:?} {mode:?} at {ms} ms");
                    }
                }
            }
        }
    }
}
#[test]
fn four_switches_off_at_an_open_door_and_stays_off() {
    for (m, contact, rail) in [
        (Model::Mb5.expect_buffered(), 1, true),
        (Model::Vb4.expect_buffered(), 1, true),
        (Model::Mb5.expect_buffered(), 2, false),
        (Model::Vb4.expect_buffered(), 2, false),
    ] {
        let mut a = unit(m, Mode::Auto, 0, 1);
        a.tag_read([1; 7], 0);
        assert!(a.step(0, 0, 0).outputs.rail);
        // The first pass reports the contact with the unit still on.
        let open = a.step(1000, contact, 0);
        assert!(open.speed.is_none() && open.outputs.rail);
        assert!(a.settings().power && a.link().model_state.power_refused);
        let off = a.step(1005, contact, 0);
        assert!(!a.settings().power);
        assert_eq!(off.outputs.rail, rail);
        // Switched on again with it open: off in the same pass.
        a.controller_mut()
            .apply(purifier_core::Request::SetPower(true))
            .unwrap();
        assert!(a.step(1010, contact, 0).speed.is_none());
        assert!(!a.settings().power);
        for now in [1015, 5000] {
            assert!(a.step(now, 0, 0).speed.is_none());
        }
        assert!(!a.link().model_state.power_refused);
        assert!(
            a.take_scan() && !a.tag_known(),
            "the filter may be another one"
        );
        a.controller_mut()
            .apply(purifier_core::Request::SetPower(true))
            .unwrap();
        let on = a.step(6000, 0, 0);
        assert!(on.speed.is_some() && on.outputs.rail);
    }
}

#[test]
fn only_the_bare_update_request_is_common_to_all_radio_dialects() {
    for m in BufferedModel::all() {
        // The v17 dialect accepts only the bare verb.
        let worded = m != Model::Mb3.expect_buffered();
        for (line, taken) in [
            (b"down update_fw auto\r".as_slice(), worded),
            (b"down update_fw force\r", worded),
            (b"down update_fw\r", true),
            (b"down update_fw now\r", false),
            (b"down update_fw auto force\r", false),
        ] {
            let mut a = unit(m, Mode::Auto, 0, 1);
            let mut out = [0; LINE_OUT];
            for now in 0..200 {
                let settings = a.settings();
                let Some(sent) =
                    a.link_mut()
                        .poll_tx(now * 100, settings, Snapshot::default(), &mut out)
                else {
                    continue;
                };
                let answer = if sent == b"get_down\r" { line } else { b"ok\r" };
                a.receive(now * 100 + 1, answer);
            }
            assert_eq!(
                a.link().update_hold(),
                taken,
                "{m:?} {}",
                String::from_utf8_lossy(line)
            );
        }
    }
}

/// A property of service 91 as the host reads it.
fn ext(a: &mut ReplayUnit, now: u64, snap: Snapshot, piid: u16) -> String {
    let mut out = [0; LINE_OUT];
    for at in now..now + 400 {
        let settings = a.settings();
        let Some(line) = a.link_mut().poll_tx(at, settings, snap, &mut out) else {
            continue;
        };
        let line = String::from_utf8(line.to_vec()).unwrap();
        if let Some(value) = line.strip_prefix(&format!("result 91 {piid} ")) {
            return value.trim_end().to_owned();
        }
        let reply = if line.starts_with("get_down") {
            format!("down get_properties 91 {piid}\r")
        } else {
            "ok\r".into()
        };
        a.receive(at, reply.as_bytes());
    }
    panic!("no answer for 91:{piid}");
}

#[test]
fn every_oled_profile_reports_the_installed_particle_sensor() {
    for model in BufferedModel::all() {
        let mut a = unit(model, Mode::Auto, 0, 1);
        let snap = a.step(0, 0, 0).snapshot;
        assert_eq!(ext(&mut a, 1000, snap, 14), "-4004");
        frame(&mut a, 2000, 20, 8, 0);
        let snap = a.step(2000, 0, 0).snapshot;
        assert_eq!(ext(&mut a, 2000, snap, 14), "0 \"H44\"");
        assert_eq!(ext(&mut a, 3000, snap, 10), "0 0");
        assert_eq!(ext(&mut a, 4000, snap, 11), "0 80");
        assert_eq!(ext(&mut a, 5000, snap, 12), "-4004");
        assert_eq!(ext(&mut a, 6000, snap, 2), "0 4071");
        // Silent for good: the values go, the kind stays.
        let mut snap = snap;
        for s in 7..30 {
            snap = a.step(s * 1000, 0, s as u32 * 200).snapshot;
        }
        assert_eq!(snap.pm25, None, "{model:?}");
        assert_eq!(ext(&mut a, 31_000, snap, 10), "-4004");
        assert_eq!(ext(&mut a, 32_000, snap, 14), "0 \"H44\"");
    }
}

#[test]
fn particle_uart_error_cannot_complete_a_frame_across_the_gap() {
    for model in BufferedModel::all() {
        let mut a = unit(model, Mode::Auto, 0, 1);
        a.step(0, 0, 0);
        // Start after wake-up, while the power schedule expects fresh data.
        frame(&mut a, 15_000, 20, 8, 0);
        assert_eq!(a.step(15_000, 0, 0).snapshot.pm25, Some(20));

        // The two prefixes have the same sum. Joining the first prefix to
        // the second suffix would pass the checksum despite the lost bytes.
        let mut words = [0; 13];
        words[1..4].copy_from_slice(&[100, 80, 9]);
        let first = encode(Reading::from_words(Kind::H44, words));
        words[1..4].copy_from_slice(&[120, 60, 19]);
        let second = encode(Reading::from_words(Kind::H44, words));
        for &byte in &first[..10] {
            a.particle_byte(19_899, byte);
        }
        a.particle_uart_error();
        for &byte in &second[10..] {
            a.particle_byte(19_901, byte);
        }
        assert_eq!(a.step(19_999, 0, 0).snapshot.pm25, Some(20), "{model:?}");
        assert_eq!(a.link().model_state.coarse, Some(8), "{model:?}");
        assert_eq!(a.step(20_000, 0, 0).snapshot.pm25, None, "{model:?}");
        assert_eq!(a.link().model_state.coarse, None, "{model:?}");

        // A complete later frame uses the timestamp of its final byte.
        for &byte in &second[..31] {
            a.particle_byte(20_001, byte);
        }
        a.particle_byte(20_010, second[31]);
        assert_eq!(a.step(20_100, 0, 0).snapshot.pm25, Some(120), "{model:?}");
        assert_eq!(a.link().model_state.coarse, Some(19), "{model:?}");
        assert_eq!(a.step(25_009, 0, 0).snapshot.pm25, Some(120), "{model:?}");
        assert_eq!(a.step(25_010, 0, 0).snapshot.pm25, None, "{model:?}");
    }
}

#[test]
fn power_off_does_not_extend_the_auto_index_or_raw_word_lifetime() {
    for model in BufferedModel::all() {
        let mut a = unit(model, Mode::Auto, 0, 1);
        a.controller_mut()
            .apply(purifier_core::Request::SetPower(false))
            .unwrap();
        frame(&mut a, 0, 20, 8, 1);
        let fresh = a.step(0, 0, 0).snapshot;
        assert_eq!(ext(&mut a, 1000, fresh, 11), "0 80");
        assert_eq!(ext(&mut a, 2000, fresh, 15), "0 39");
        a.step(4999, 0, 0);
        assert_eq!(a.link().model_state.coarse, Some(39));
        let held = a.step(5000, 0, 0).snapshot;
        assert_eq!(a.link().model_state.coarse, None);
        assert_eq!(ext(&mut a, 5000, held, 15), "-4004");
        assert_eq!(ext(&mut a, 6000, held, 11), "-4004");
    }
}

#[test]
fn displayed_pm10_requires_a_fresh_frame_of_the_right_kind() {
    for model in BufferedModel::all() {
        let mut a = unit(model, Mode::Auto, 0, 1);
        a.controller_mut()
            .apply(purifier_core::Request::SetPower(false))
            .unwrap();
        let mut words = [0; 13];
        words[1] = 30;
        words[2] = 80;
        for byte in encode(Reading::from_words(Kind::H42, words)) {
            a.particle_byte(0, byte);
        }
        assert_eq!(a.step(0, 0, 0).snapshot.display_pm10, Some(80));
        assert_eq!(a.step(4999, 0, 0).snapshot.display_pm10, Some(80));
        let expired = a.step(5000, 0, 0).snapshot;
        assert_eq!(expired.particles.pm10, None);
        assert_eq!(expired.display_pm10, None);
        frame(&mut a, 5010, 20, 8, 0);
        assert_eq!(a.step(5010, 0, 0).snapshot.display_pm10, None);
    }
}

// Expected initial standby cutoff and first frame deadline when powered on.
// The continuous sensor has no standby cutoff or wake-up grace period.
fn particle_timing_ms(model: BufferedModel) -> (Option<u64>, u64) {
    match model.model() {
        Model::Mb3 => (None, 5_000),
        Model::Meb1 => (Some(0), 14_000),
        Model::Za1 => (Some(2_000), 14_000),
        Model::Mb5 | Model::Vb4 => (Some(4_500), 14_000),
        Model::Mb4 | Model::Mb4a | Model::Rmb1 => unreachable!(),
    }
}

#[test]
fn standby_keeps_sensor_identity_and_holds_only_pm25_when_frames_are_not_due() {
    for model in BufferedModel::all() {
        let mut a = unit(model, Mode::Auto, 0, 1);
        a.controller_mut()
            .apply(purifier_core::Request::SetPower(false))
            .unwrap();
        frame(&mut a, 0, 20, 8, 0);
        let (cutoff, _) = particle_timing_ms(model);
        let early = [0, 1000, 1999, 2000, 3000, 4000, 4499, 4500, 4999];
        for ms in early.into_iter().chain((5000..60_000).step_by(1000)) {
            let d = a.step(ms, 0, 0);
            let p = d.snapshot.particles;
            let sensor_on = cutoff.is_none_or(|at| ms < at);
            let fine = (ms < 5000 || !sensor_on).then_some(20);
            assert_eq!(
                (d.snapshot.pm25, p.pm10, p.kind),
                (fine, (ms < 5000).then_some(80), Some(0x44)),
                "{model:?} at {ms} ms"
            );
            assert_eq!(d.outputs.sensor, sensor_on, "{model:?} at {ms} ms");
        }
    }
}

#[test]
fn a_written_curve_drives_every_board() {
    for model in BufferedModel::all() {
        let mut a = unit(model, Mode::Auto, 0, 1);
        let params = purifier_core::curve::CurveParams {
            gamma_x100: 150,
            offset: 0,
            cap: 5,
        };
        let mut last = (0, 0);
        for ms in (0..90_000u64).step_by(5) {
            // Start on the local default, then change the shape during the ramp.
            if ms == 8_000 {
                a.controller_mut()
                    .set_curve(purifier_core::CurveSet::Auto, 1, params)
                    .unwrap();
            }
            if ms % 1000 == 0 {
                frame(&mut a, ms, 60, 1, 0);
            }
            let d = a.step(ms, 0, (ms / 8) as u32);
            let f = d.snapshot.curve.unwrap().record.fields();
            last = (f[14].unwrap(), f[15].unwrap());
            if ms % 5000 == 0 {
                println!("{model:?} {ms} {:?} {last:?} {:?}", f[13], d.speed);
            }
        }
        assert!(last.0 > 900 && last.0 == last.1, "{model:?} {last:?}");
    }
}

#[test]
fn short_openings_inhibit_drive_and_only_edge_latched_contacts_cancel_power() {
    for model in BufferedModel::all() {
        let mut unit = unit(model, Mode::Auto, 0, 1);
        unit.step(0, 0, 0);
        let open = unit.step(
            1000,
            if matches!(model.model(), Model::Mb5 | Model::Vb4) {
                2
            } else {
                1
            },
            200,
        );
        assert!(open.speed.is_none(), "{model:?}");
        let closed = unit.step(1005, 0, 200);
        // The 3H interlock cuts drive immediately. Its motor supervisor
        // requires a sustained 250 ms opening to withdraw the power request.
        if model == Model::Mb3.expect_buffered() {
            assert!(unit.settings().power);
            continue;
        }
        assert!(
            !unit.settings().power,
            "{model:?}: short opening was forgotten"
        );
        if matches!(model.model(), Model::Mb5 | Model::Vb4) {
            assert!(
                !closed.outputs.rail,
                "the grille opening must also drop the rail"
            );
        }
        assert!(unit.step(2000, 0, 200).speed.is_none());
    }
}

#[test]
fn the_radio_hold_ends_at_the_first_frame_deadline() {
    for model in BufferedModel::all() {
        let mut a = unit(model, Mode::Auto, 0, 1);
        frame(&mut a, 0, 20, 8, 1);
        assert_eq!(a.control(0, 0, Feedback::default()).snapshot.pm25, Some(20));
        // Continuous acquisition expires with the frame. A switched sensor
        // may hold the fine reading for the radio during its 14 s wake-up.
        let (_, deadline) = particle_timing_ms(model);
        let held = a.control(deadline - 1, 0, Feedback::default()).snapshot;
        assert_eq!(held.pm25, Some(20), "{model:?}");
        assert!(!held.pm_fault);
        let expired = a.control(deadline, 0, Feedback::default()).snapshot;
        assert_eq!(expired.pm25, None, "{model:?}");
        assert!(expired.pm_fault, "{model:?}");
        // H43 preserves a measured zero on every wire profile.
        a.particle_batch(
            deadline + 1,
            &encode(Reading::from_words(Kind::H43, [0; 13])),
        );
        let zero = a.control(deadline + 1, 0, Feedback::default()).snapshot;
        assert_eq!(zero.pm25, Some(0), "{model:?}");
        assert!(!zero.pm_fault);
    }
}
