//! The controller's side of the curve: when it is ready and active, the mode generation, and the
//! commands of the host.
use super::{Y, params, settings, table};
use purifier_core::curve::{CurveParams, CurveSet, PM25_ANCHORS};
use purifier_core::{CAUSE_CONTEXT, CAUSE_INTENT, Controller, CurveReject, Mode, Request};

fn ctl(power: bool, mode: Mode) -> Controller {
    Controller::new(settings(power, mode), Some(table(Y)))
}

#[test]
fn calibration_activates_the_boot_parameters_without_a_host_write() {
    let mut ctl = Controller::new(settings(true, Mode::Auto), None);
    assert_eq!((ctl.anchor_y(), ctl.curve_ready()), (None, false));
    assert_eq!(
        ctl.set_curve(CurveSet::Auto, 1, params(100, 0, 5)),
        Err(CurveReject::Unsupported)
    );
    ctl.set_table(Some(table(Y)));
    assert_eq!(
        (ctl.anchor_x(), ctl.anchor_y()),
        (PM25_ANCHORS, Some([390, 1005, 1363, 1506, 1721, 2150]))
    );
    assert_eq!((ctl.curve_ready(), ctl.curve_active()), (true, true));
    assert_eq!(ctl.curve(CurveSet::Auto).rev, 0);
    assert_eq!(ctl.curve(CurveSet::Sleep).rev, 0);
    ctl.set_curve(CurveSet::Sleep, 1, params(100, 0, 1))
        .unwrap();
    assert!(ctl.curve_active());
}

#[test]
fn every_power_or_mode_intent_grows_the_generation() {
    let mut c = ctl(true, Mode::Auto);
    c.apply(Request::SetMode(Mode::Auto)).unwrap();
    assert_eq!(c.mode_gen(), 1, "also without a change");
    c.apply(Request::SetPower(true)).unwrap();
    assert_eq!(c.mode_gen(), 2);
    c.apply(Request::SetBuzzer(false)).unwrap();
    assert_eq!(c.mode_gen(), 2);
    // SetMode while off keeps the mode, stays off and counts.
    c.apply(Request::SetPower(false)).unwrap();
    c.apply(Request::SetMode(Mode::Sleep)).unwrap();
    assert_eq!(c.mode_gen(), 4);
    assert!(!c.settings().power);
    assert_eq!(c.settings().mode, Mode::Sleep);
}

#[test]
fn set_curve_refuses_a_bad_value_before_a_missing_table() {
    let mut inactive = Controller::new(settings(true, Mode::Auto), None);
    assert_eq!(
        inactive.set_curve(CurveSet::Auto, 0, CurveParams::AUTO_DEFAULT),
        Err(CurveReject::OutOfRange)
    );
    assert_eq!(
        inactive.set_curve(CurveSet::Auto, 1, params(300, 0, 5)),
        Err(CurveReject::OutOfRange)
    );
    assert_eq!(
        inactive.set_curve(CurveSet::Auto, 1, CurveParams::AUTO_DEFAULT),
        Err(CurveReject::Unsupported)
    );
    let mut c = ctl(true, Mode::Auto);
    assert_eq!(c.set_curve(CurveSet::Sleep, 7, params(160, 5, 1)), Ok(()));
    assert_eq!(c.curve(CurveSet::Sleep).rev, 7);
    assert_eq!(c.curve(CurveSet::Sleep).params, params(160, 5, 1));
    assert_eq!(c.curve(CurveSet::Auto).rev, 0);
}

#[test]
fn a_conditional_mode_change_needs_matching_state_and_counts_only_as_a_start() {
    let mut c = ctl(true, Mode::Auto);
    c.set_curve(CurveSet::Sleep, 3, CurveParams::SLEEP_DEFAULT)
        .unwrap();
    let r#gen = c.mode_gen();
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Auto, 3, false),
        Err(CurveReject::OutOfRange)
    );
    assert_eq!(
        c.set_mode_if(Mode::Favorite, r#gen, CurveSet::Auto, 3, false),
        Err(CurveReject::OutOfRange)
    );
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Sleep, 0, false),
        Err(CurveReject::OutOfRange)
    );
    let mut inactive = Controller::new(settings(true, Mode::Auto), None);
    assert_eq!(
        inactive.set_mode_if(Mode::Sleep, 0, CurveSet::Sleep, 3, false),
        Err(CurveReject::Unsupported)
    );
    assert_eq!(
        c.set_mode_if(
            Mode::Sleep,
            r#gen.wrapping_add(1),
            CurveSet::Sleep,
            3,
            false
        ),
        Err(CurveReject::Stale)
    );
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Sleep, 4, false),
        Err(CurveReject::Stale)
    );
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Sleep, 3, true),
        Err(CurveReject::Stale),
        "a start while on"
    );
    // A context switch: the mode changes, the generation does not, the cause is context.
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Sleep, 3, false),
        Ok(true)
    );
    assert_eq!(c.mode_gen(), r#gen);
    assert_eq!(c.last_mode_cause(), CAUSE_CONTEXT);
    // Not from favorite, not while off.
    c.apply(Request::SetMode(Mode::Favorite)).unwrap();
    assert_eq!(c.last_mode_cause(), CAUSE_INTENT);
    let r#gen = c.mode_gen();
    assert_eq!(
        c.set_mode_if(Mode::Auto, r#gen, CurveSet::Auto, 0, false),
        Err(CurveReject::OutOfRange)
    );
    c.set_curve(CurveSet::Auto, 1, CurveParams::AUTO_DEFAULT)
        .unwrap();
    assert_eq!(
        c.set_mode_if(Mode::Auto, r#gen, CurveSet::Auto, 1, false),
        Err(CurveReject::Stale)
    );
    c.apply(Request::SetPower(false)).unwrap();
    let r#gen = c.mode_gen();
    assert_eq!(
        c.set_mode_if(Mode::Auto, r#gen, CurveSet::Auto, 1, false),
        Err(CurveReject::Stale)
    );
    // A start from off, in any mode: power on, mode set, one count.
    assert_eq!(
        c.set_mode_if(Mode::Auto, r#gen, CurveSet::Auto, 1, true),
        Ok(true)
    );
    assert_eq!(c.mode_gen(), r#gen.wrapping_add(1));
    assert!(c.settings().power);
    assert_eq!(c.settings().mode, Mode::Auto);
    assert_eq!(c.last_mode_cause(), CAUSE_INTENT);
}

#[test]
fn a_request_for_another_generation_is_refused_and_an_accepted_one_counts_once() {
    let mut c = Controller::new(settings(false, Mode::Auto), None);
    assert_eq!(c.set_if_gen(0, None, None), Err(CurveReject::OutOfRange));
    assert_eq!(c.set_if_gen(1, Some(true), None), Err(CurveReject::Stale));
    assert_eq!(c.set_if_gen(0, Some(true), Some(Mode::Favorite)), Ok(true));
    assert_eq!(c.mode_gen(), 1);
    assert!(c.settings().power);
    assert_eq!(c.settings().mode, Mode::Favorite);
    // Power off with a mode: the mode is kept for later.
    assert_eq!(c.set_if_gen(1, Some(false), Some(Mode::Sleep)), Ok(true));
    assert_eq!(c.mode_gen(), 2);
    assert_eq!(c.settings().mode, Mode::Sleep);
    assert!(!c.settings().power);
    // The same values again still count.
    assert_eq!(c.set_if_gen(2, Some(false), None), Ok(false));
    assert_eq!(c.mode_gen(), 3);
}

#[test]
fn the_generation_wraps() {
    let mut c = ctl(true, Mode::Auto);
    for _ in 0..=u32::from(u16::MAX) {
        c.apply(Request::SetPower(true)).unwrap();
    }
    assert_eq!(c.mode_gen(), 0);
}

#[test]
fn a_power_dip_is_seen_once() {
    let mut c = ctl(true, Mode::Auto);
    assert!(!c.take_power_dip());
    c.apply(Request::SetPower(false)).unwrap();
    c.apply(Request::SetPower(true)).unwrap();
    assert!(c.take_power_dip(), "off then on between two looks");
    assert!(!c.take_power_dip());
}
