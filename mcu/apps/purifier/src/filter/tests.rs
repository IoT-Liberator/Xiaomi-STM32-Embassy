//! The account, reader events and wire rounding use synthetic tag records.
use super::TagAccount;
use crate::{Appliance, Feedback};
use product_inputs::Model;
use purifier_sensors::rfid::WriteIntent;

#[test]
fn a_checkpoint_keeps_the_greater_use_of_the_same_filter() {
    let mut f = TagAccount::new(crate::model::outputs(Model::Vb4).filter);
    assert_eq!(f.life(), None);
    assert!(!f.read([1; 7], 3600));
    for s in 0..=300 {
        f.step(s * 1000, true, 0, None, 0, &purifier_profiles::VB4);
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
            &purifier_profiles::VB4,
        );
    }
    assert_eq!(f.use_s(), 4000 + 17);
    f.step(400_000, false, 5, None, 0, &purifier_profiles::VB4);
    f.step(400_500, true, 5, None, 0, &purifier_profiles::VB4);
    assert_eq!(f.use_s(), 4017);
    // A page gone wrong is not taken over.
    assert!(!f.read([1; 7], u32::MAX));
    assert_eq!(f.use_s(), 4017);
}

#[test]
fn rereading_the_same_filter_preserves_half_seconds_after_invalidation() {
    for model in [Model::Mb3, Model::Meb1, Model::Mb5, Model::Vb4, Model::Za1] {
        let mut f = TagAccount::new(crate::model::outputs(model).filter);
        assert!(!f.read([1; 7], 3600));
        f.describe([7; 16]);
        f.step(0, true, 3, None, 0, &purifier_profiles::VB4);
        f.step(1000, true, 3, None, 0, &purifier_profiles::VB4);
        assert_eq!(f.use_s(), 3601);
        assert!(!f.read([1; 7], 3601));

        f.forget();
        assert!(!f.known() && !f.missing() && !f.write_due());
        assert!(f.life().is_none() && f.days_left().is_none() && f.tag().is_none());
        f.step(1100, false, 3, None, 0, &purifier_profiles::VB4);
        f.set_hours(0);
        assert!(!f.read([1; 7], 3600));
        assert_eq!(f.tag().unwrap().pages, None);
        f.step(2000, true, 3, None, 0, &purifier_profiles::VB4);
        f.step(3000, true, 3, None, 0, &purifier_profiles::VB4);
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
        let mut f = TagAccount::new(crate::model::outputs(Model::Vb4).filter);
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
    for (model, used, percent) in [
        (Model::Meb1, 1000, 88),
        (Model::Meb1, 8000, 3),
        (Model::Vb4, 1000, 86),
        (Model::Mb5, 10, 100),
        (Model::Za1, 10, 99),
        (Model::Za1, 4000, 0),
    ] {
        assert_eq!(
            crate::model::outputs(model).filter.percent(used),
            percent,
            "{model:?}"
        );
    }
}

#[test]
fn a_host_command_can_lower_use_of_the_current_tag() {
    let mut f = TagAccount::new(crate::model::outputs(Model::Vb4).filter);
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
    let mut f = TagAccount::new(crate::model::outputs(Model::Vb4).filter);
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

fn appliance_with_current_tag(model: Model) -> Appliance {
    let mut app = Appliance::new(model, Default::default(), 0);
    app.restore(None);
    app.tag_read([1; 7], 7200);
    app.control(0, 0, Feedback::default());
    app
}

#[test]
fn a_mirror_is_applied_before_tag_writes_and_never_transfers_a_reset() {
    for model in [Model::Mb3, Model::Meb1, Model::Mb5, Model::Vb4, Model::Za1] {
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
    for model in [Model::Mb3, Model::Meb1, Model::Mb5, Model::Vb4, Model::Za1] {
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
    let mut app = appliance_with_current_tag(Model::Vb4);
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

fn one_window(model: Model, mirrored: bool, demand: u16) -> (u32, u8) {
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
        assert_eq!(one_window(Model::Vb4, mirror, 1650), (41, 100));
        assert_eq!(one_window(Model::Meb1, mirror, 1650), (0, 100));
    }
}

#[test]
fn the_timer_cannot_merge_adjacent_delivery_points() {
    // At 769 and 770 RPM the command clock is the same. Interpolated
    // delivery is 107 and 108 m³/h, respectively, before window rounding.
    assert_eq!(one_window(Model::Mb3, true, 769), (8, 99));
    assert_eq!(one_window(Model::Mb3, true, 770), (9, 99));
    assert_eq!(one_window(Model::Mb3, false, 2150), (33, 99));
    assert_eq!(one_window(Model::Mb3, true, 1000).0, 12);
    assert_eq!(one_window(Model::Mb3, true, 1632).0, 24);
    assert_eq!(one_window(Model::Mb3, true, 0).0, 0);
}
