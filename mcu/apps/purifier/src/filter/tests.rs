//! The account, reader events and wire rounding use synthetic tag records.
use super::TagAccount;
use crate::{Appliance, Feedback};
use product_inputs::BufferedModel;
use purifier_profiles::Model;
use purifier_profiles::catalogue::vb4::PRODUCT as FOUR_PRO;
use purifier_sensors::rfid::WriteIntent;

#[test]
fn a_checkpoint_keeps_the_greater_use_of_the_same_filter() {
    let mut f = TagAccount::new(FOUR_PRO.filter_lifetime);
    assert_eq!(f.life(), None);
    assert!(!f.read([1; 7], 3600));
    for s in 0..=300 {
        f.step(s * 1000, true, 0, None, 0, FOUR_PRO.motor);
    }
    assert_eq!(f.use_s(), 3900);
    assert!(f.write_due());
    assert!(f.read([1; 7], 3600), "the tag is behind");
    assert!(!f.read([1; 7], 4000), "the tag is ahead");
    assert_eq!(f.use_s(), 4000);
    f.written();
    assert!(!f.write_due());
    // 1.5 and 2 in worse air, nothing while off.
    for s in 301..=310 {
        f.step(
            s * 1000,
            true,
            if s <= 305 { 3 } else { 5 },
            None,
            0,
            FOUR_PRO.motor,
        );
    }
    assert_eq!(f.use_s(), 4000 + 17);
    f.step(400_000, false, 5, None, 0, FOUR_PRO.motor);
    f.step(400_500, true, 5, None, 0, FOUR_PRO.motor);
    assert_eq!(f.use_s(), 4017);
    // A page gone wrong is not taken over.
    assert!(!f.read([1; 7], u32::MAX));
    assert_eq!(f.use_s(), 4017);
}

#[test]
fn rereading_the_same_filter_preserves_half_seconds_after_invalidation() {
    for model in [
        Model::Mb3.expect_buffered(),
        Model::Meb1.expect_buffered(),
        Model::Mb5.expect_buffered(),
        Model::Vb4.expect_buffered(),
        Model::Za1.expect_buffered(),
    ] {
        let mut f = TagAccount::new(model.product().filter_lifetime);
        assert!(!f.read([1; 7], 3600));
        f.describe([7; 16]);
        f.step(0, true, 3, None, 0, FOUR_PRO.motor);
        f.step(1000, true, 3, None, 0, FOUR_PRO.motor);
        assert_eq!(f.use_s(), 3601);
        assert!(!f.read([1; 7], 3601));

        f.forget();
        assert!(!f.known() && !f.missing() && !f.write_due());
        assert!(f.life().is_none() && f.days_left().is_none() && f.tag().is_none());
        f.step(1100, false, 3, None, 0, FOUR_PRO.motor);
        f.set_hours(0);
        assert!(!f.read([1; 7], 3600));
        assert_eq!(f.tag().unwrap().pages, None);
        f.step(2000, true, 3, None, 0, FOUR_PRO.motor);
        f.step(3000, true, 3, None, 0, FOUR_PRO.motor);
        assert_eq!(f.use_s(), 3603, "{model:?}");

        f.lost();
        assert!(!f.known() && f.missing() && !f.write_due());
        assert!(f.life().is_none() && f.days_left().is_none() && f.tag().is_none());
        assert!(!f.read([1; 7], 3500));
        assert_eq!(f.use_s(), 3603);
        assert!(!f.read([2; 7], 7));
        assert_eq!(f.use_s(), 7);
    }
}

#[test]
fn life_is_a_share_of_7000_hours() {
    for (hours, pct, days) in [
        (0, 100, 291),
        (69, 100, 288),
        (70, 99, 288),
        (3500, 50, 145),
        (6999, 1, 0),
        (7000, 0, 0),
        (9000, 0, 0),
    ] {
        let mut f = TagAccount::new(FOUR_PRO.filter_lifetime);
        f.read([1; 7], hours * 3600);
        let life = f.life().unwrap();
        assert_eq!(
            (life.life_pct, u32::from(life.used_hours), f.days_left()),
            (pct, hours, Some(days))
        );
    }
}

#[test]
fn each_model_rounds_the_rest_of_its_filter_as_its_original() {
    for (model, used, percent, days) in [
        (Model::Mb3.expect_buffered(), 1000, 71, 104),
        (Model::Meb1.expect_buffered(), 1000, 88, 300),
        (Model::Meb1.expect_buffered(), 8000, 3, 8),
        (Model::Vb4.expect_buffered(), 1000, 86, 250),
        (Model::Mb5.expect_buffered(), 10, 100, 291),
        (Model::Za1.expect_buffered(), 10, 99, 145),
        (Model::Za1.expect_buffered(), 4000, 0, 0),
    ] {
        for mirrored in [true, false] {
            let mut app = Appliance::new(model, Default::default(), 0);
            app.restore(None);
            if mirrored {
                app.restore_filter_mirror(Some([1; 7]), used * 3600, false);
            }
            app.tag_read([1; 7], used * 3600);
            let life = app
                .control(0, 0, Feedback::default())
                .snapshot
                .filter
                .unwrap();
            assert_eq!(
                (
                    life.life_pct,
                    u32::from(life.used_hours),
                    app.link().model_state.filter_days
                ),
                (percent, used, Some(days)),
                "{model:?}, mirrored={mirrored}"
            );
        }
    }
}

#[test]
fn v17_lifetime_updates_change_the_snapshot_and_days_without_resetting_wear() {
    let mut app = appliance_with_current_tag(Model::Mb3.expect_buffered());
    app.set_filter_use(1000 * 3600 + 3599);
    for (hours, percent, days) in [
        (2000, 50, 41),
        (6000, 83, 208),
        (1999, 71, 104),
        (6001, 71, 104),
        (8200, 71, 104),
        (u32::MAX, 71, 104),
    ] {
        app.set_filter_max(hours);
        let life = app
            .control(1, 0, Feedback::default())
            .snapshot
            .filter
            .unwrap();
        assert_eq!(
            (
                life.life_pct,
                life.used_hours,
                app.link().model_state.filter_days
            ),
            (percent, 1000, Some(days)),
            "stored lifetime {hours}"
        );
        assert_eq!(app.filter_use(), 1000 * 3600 + 3599);
    }
}

#[test]
fn a_host_command_can_lower_use_of_the_current_tag() {
    let mut f = TagAccount::new(FOUR_PRO.filter_lifetime);
    f.set_hours(5);
    assert!(!f.write_due() && !f.explicit_write());
    f.read([1; 7], 7200);
    f.set_hours(1);
    assert!(f.write_due() && f.explicit_write());
    assert!(f.read([1; 7], 7200));
    assert_eq!(f.use_s(), 3600);
    assert!(!f.read([1; 7], 3600));
    assert!(f.explicit_write());
    f.written();
    assert!(!f.write_due() && !f.explicit_write());
    assert!(!f.read([1; 7], 3700));
    assert_eq!(f.use_s(), 3700);
}

#[test]
fn losing_or_replacing_the_tag_revokes_an_explicit_write() {
    let mut f = TagAccount::new(FOUR_PRO.filter_lifetime);
    f.read([1; 7], 7200);
    f.set_hours(0);
    f.forget();
    assert!(!f.write_due() && !f.explicit_write());
    assert!(!f.read([1; 7], 7200));
    assert_eq!(f.use_s(), 7200);

    f.set_hours(0);
    f.lost();
    assert!(!f.write_due() && !f.explicit_write());
    assert!(!f.read([1; 7], 7200));
    assert_eq!(f.use_s(), 7200);

    f.set_hours(0);
    assert!(!f.read([2; 7], 20));
    assert!(!f.write_due() && !f.explicit_write());
    assert_eq!(f.use_s(), 20);
}

fn appliance_with_current_tag(model: BufferedModel) -> Appliance {
    let mut app = Appliance::new(model, Default::default(), 0);
    app.restore(None);
    app.tag_read([1; 7], 7200);
    app.control(0, 0, Feedback::default());
    app
}

#[test]
fn a_mirror_is_applied_before_tag_writes_and_never_transfers_a_reset() {
    for model in [
        Model::Mb3.expect_buffered(),
        Model::Meb1.expect_buffered(),
        Model::Mb5.expect_buffered(),
        Model::Vb4.expect_buffered(),
        Model::Za1.expect_buffered(),
    ] {
        let mut app = Appliance::new(model, Default::default(), 0);
        app.restore(None);
        app.restore_filter_mirror(Some([1; 7]), 7200, false);
        app.tag_read([1; 7], 3600);
        assert_eq!(app.take_filter_record(), Some((Some([1; 7]), 7200)));
        app.reset_filter();
        app.tag_read([2; 7], 600);
        assert_eq!(app.pending_tag_write(), None);
        assert_eq!(app.take_filter_record(), Some((Some([2; 7]), 600)));
        app.set_filter_use(120);
        assert_eq!(app.pending_tag_write(), Some(([2; 7], 120)));
        app.tag_written();
        app.tag_read([2; 7], 600);
        assert_eq!(app.filter_use(), 600);
    }
}

#[test]
fn an_open_cover_revokes_the_explicit_write_before_the_next_scan() {
    for model in [
        Model::Mb3.expect_buffered(),
        Model::Meb1.expect_buffered(),
        Model::Mb5.expect_buffered(),
        Model::Vb4.expect_buffered(),
        Model::Za1.expect_buffered(),
    ] {
        let mut app = appliance_with_current_tag(model);
        app.link_mut().model_state.filter_set = Some(1);
        app.control(1, 0, Feedback::default());
        assert_eq!(app.pending_tag_write(), Some(([1; 7], 3600)));
        assert_eq!(app.tag_write_intent(), WriteIntent::Explicit);

        // The door opens before the reader takes the pending write.
        app.link_mut().model_state.filter_set = Some(0);
        let opened = app.control(2, 1, Feedback::default());
        assert!(opened.snapshot.filter.is_none(), "{model:?}");
        assert!(!app.tag_known());
        assert_eq!(app.pending_tag_write(), None);
        assert_eq!(app.tag_write_intent(), WriteIntent::Checkpoint);
        assert!(app.link_mut().model_state.filter_set.is_none());
        assert!(app.link_mut().model_state.tag.is_none());
        // An observation from the previous closed interval cannot rearm it.
        assert!(!app.tag_read([1; 7], 7200));
        assert!(!app.tag_known());

        app.link_mut().model_state.filter_set = Some(0);
        app.control(3, 0, Feedback::default());
        assert!(app.take_scan());
        assert_eq!(app.pending_tag_write(), None);
        app.tag_read([1; 7], 7200);
        app.control(4, 0, Feedback::default());
        assert_eq!(app.filter_use(), 7200);
        assert_eq!(app.pending_tag_write(), None);
    }
}

#[test]
fn an_observed_tag_loss_or_swap_revokes_queued_hours_before_control() {
    let mut app = appliance_with_current_tag(Model::Vb4.expect_buffered());
    app.link_mut().model_state.filter_set = Some(0);
    app.tag_read([2; 7], 5000);
    assert!(app.link_mut().model_state.filter_set.is_none());
    assert!(app.link_mut().model_state.tag.is_none());
    app.control(1, 0, Feedback::default());
    assert_eq!(app.filter_use(), 5000);
    assert_eq!(app.pending_tag_write(), None);

    app.link_mut().model_state.filter_set = Some(0);
    app.tag_missing();
    assert!(app.link_mut().model_state.filter_set.is_none());
    assert!(app.link_mut().model_state.tag.is_none());
    app.tag_read([2; 7], 5000);
    app.control(2, 0, Feedback::default());
    assert_eq!(app.filter_use(), 5000);
    assert_eq!(app.pending_tag_write(), None);
}

fn one_window(model: BufferedModel, mirrored: bool, demand: u16) -> (u32, u8) {
    use purifier_core::profile::{AirSample, Rpm};
    let mut app = Appliance::new(model, Default::default(), 0);
    app.restore(None);
    if mirrored {
        app.restore_filter_mirror(Some([1; 7]), 3600, false);
    }
    app.tag_read([1; 7], 3600);
    let sample = AirSample {
        pm25: Some(12),
        coarse: None,
    };
    for s in 0..=300 {
        app.account_filter(s * 1000, 0, Rpm::new(388), sample, Rpm::new(demand));
        if s < 300 {
            assert!(app.take_filter_statistics().is_none());
        }
    }
    let stats = app.take_filter_statistics().expect("running window");
    assert_eq!(
        (stats.aqi, stats.running_s, app.filter_use()),
        (12, 300, 3900)
    );
    (stats.volume, app.io.filter.life().unwrap().life_pct)
}

#[test]
fn the_mirror_does_not_choose_delivery_or_life_rounding() {
    for mirror in [true, false] {
        assert_eq!(
            one_window(Model::Vb4.expect_buffered(), mirror, 1650),
            (41, 100)
        );
        assert_eq!(
            one_window(Model::Meb1.expect_buffered(), mirror, 1650),
            (0, 100)
        );
    }
}

#[test]
fn the_timer_cannot_merge_adjacent_delivery_points() {
    // At 769 and 770 RPM the command clock is the same. Interpolated
    // delivery is 107 and 108 m³/h, respectively, before window rounding.
    assert_eq!(one_window(Model::Mb3.expect_buffered(), true, 769), (8, 99));
    assert_eq!(one_window(Model::Mb3.expect_buffered(), true, 770), (9, 99));
    assert_eq!(
        one_window(Model::Mb3.expect_buffered(), false, 2150),
        (33, 99)
    );
    assert_eq!(one_window(Model::Mb3.expect_buffered(), true, 1000).0, 12);
    assert_eq!(one_window(Model::Mb3.expect_buffered(), true, 1632).0, 24);
    assert_eq!(one_window(Model::Mb3.expect_buffered(), true, 0).0, 0);
}

#[test]
fn an_unavailable_tag_does_not_suspend_machine_statistics() {
    use purifier_core::profile::{AirSample, Rpm};
    for interrupted in [true, false] {
        let mut unit = Appliance::new(Model::Mb3.expect_buffered(), Default::default(), 0);
        unit.restore(None);
        if interrupted {
            unit.restore_filter_mirror(None, 1800, true);
        }
        unit.tag_missing();
        for s in 0..=300 {
            unit.account_filter(
                s * 1000,
                0,
                Rpm::new(390),
                AirSample {
                    pm25: Some(50),
                    coarse: None,
                },
                Rpm::new(2150),
            );
        }
        let stats = unit.take_filter_statistics().unwrap();
        assert_eq!((stats.running_s, stats.aqi, stats.volume), (300, 50, 33));
        assert!(unit.take_scan());
        assert_eq!(unit.filter_use(), 0);
        assert!(unit.take_filter_record().is_none());
        assert!(unit.pending_tag_write().is_none());
        assert!(unit.io.filter.life().is_none());
        unit.tag_read([7; 7], 100);
        assert_eq!(unit.filter_use(), 100);
    }
}

#[test]
fn missing_filter_and_favorite_are_observable_without_a_switched_supply() {
    for model in BufferedModel::all() {
        let mut unit = Appliance::new(model, Default::default(), 0);
        unit.restore(None);
        unit.tag_missing();
        unit.control(1, 0, Default::default());
        let state = &unit.link().model_state;
        assert!(state.filter_missing, "{model:?}");
        assert_eq!(state.favorite_rpm, unit.controller().favorite_rpm());
    }
}

#[test]
fn a_stale_sample_cannot_trigger_an_early_tag_checkpoint() {
    for model in BufferedModel::all() {
        let mut app = Appliance::new(model, Default::default(), 0);
        let account = &mut app.io.filter;
        let speeds = crate::product(model).speeds;
        let uid = [7; 7];
        account.read(uid, 3600);
        // One valid second, a late timestamp and many passes before the next second.
        for ms in [0, 1000, 999].into_iter().chain(1001..2000) {
            account.step(ms, true, 3, None, 0, speeds);
        }
        assert_eq!(account.use_s(), 3601, "{model:?}");
        assert!(!account.write_due());
        assert!(!account.read(uid, 3601));
        for second in 2..=300 {
            account.step(second * 1000, true, 3, None, 0, speeds);
        }
        assert!(account.write_due());
        assert_eq!(account.use_s(), 4050);
        assert!(account.read(uid, 3601));
        assert_eq!(app.take_filter_statistics().unwrap().running_s, 300);
    }
}
