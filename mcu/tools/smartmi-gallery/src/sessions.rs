//! Reproducible inputs for the gallery. Read each view back through the
//! application after a command, panel gesture, observation or restart.
use crate::view::Screen;
use fan::{Fan, PanelAction};
use fan_boards::{ZA3, ZA4, ZA5};
use humidifier::{Humidifier, Observations};
use smartmi_link::{Properties, Revision, Value};

type Frames = Vec<(&'static str, Screen)>;

pub fn gallery() -> Frames {
    let mut frames = Vec::new();
    wind(&mut frames);
    held_stop(&mut frames);
    panel(&mut frames);
    climate(&mut frames);
    frames
}

fn wind(frames: &mut Frames) {
    let mut fan = Fan::new(&ZA3);
    let revision = Revision::Za3V13;
    frames.push(("za3-off", Screen::fan(revision, &fan)));
    fan.write_legacy("fan_level", Value::Int(2)).unwrap();
    fan.write_legacy("angle", Value::Int(60)).unwrap();
    fan.write_legacy("poweroff_time", Value::Int(90)).unwrap();
    frames.push(("za3-straight", Screen::fan(revision, &fan)));
    fan.write_legacy("natural_level", Value::Int(63)).unwrap();
    fan.advance(30);
    frames.push(("za3-natural", Screen::fan(revision, &fan)));
    fan.report_stall();
    frames.push(("za3-stall", Screen::fan(revision, &fan)));
}

fn held_stop(frames: &mut Frames) {
    // Unlock the same running state with and without a held stop.
    let mut fan = Fan::new(&ZA4);
    fan.write_legacy("fan_level", Value::Int(3)).unwrap();
    fan.write_legacy("poweroff_time", Value::Int(45)).unwrap();
    fan.write_legacy("child_lock", Value::Text("on")).unwrap();
    assert!(fan.sample_legacy_stop(true).is_none());
    frames.push(("za4-locked", Screen::fan(Revision::Za4V14, &fan)));
    for (held, name) in [(true, "za4-held"), (false, "za4-released")] {
        let mut trial = fan.clone();
        trial.sample_legacy_stop(held);
        trial
            .write_legacy("child_lock", Value::Text("off"))
            .unwrap();
        trial.sample_legacy_stop(held);
        frames.push((name, Screen::fan(Revision::Za4V14, &trial)));
    }

    let mut restored = Fan::new(&ZA4);
    assert!(restored.restore_settings_for(Revision::Za4V13, fan.settings()));
    frames.push(("za4-restart", Screen::fan(Revision::Za4V13, &restored)));
}

fn panel(frames: &mut Frames) {
    let mut fan = Fan::new(&ZA5);
    let revision = Revision::Za5V24;
    fan.panel(PanelAction::Speed).unwrap();
    fan.panel(PanelAction::Speed).unwrap();
    fan.panel(PanelAction::Swing).unwrap();
    fan.write_numeric(2, 10, Value::Int(5)).unwrap();
    frames.push(("za5-swing", Screen::fan(revision, &fan)));
    fan.write_numeric(3, 1, Value::Bool(true)).unwrap();
    assert!(fan.panel(PanelAction::Speed).is_none());
    fan.elapse(1_200);
    frames.push(("za5-locked", Screen::fan(revision, &fan)));
    let running = fan.settings();
    fan.panel(PanelAction::Stop).unwrap();
    frames.push(("za5-stop", Screen::fan(revision, &fan)));

    // Replay the same interrupted session, before the explicit stop.
    for (revision, name) in [
        (Revision::Za5V18, "za5-restart-0018"),
        (Revision::Za5V24, "za5-restart-0024"),
    ] {
        let mut restored = Fan::new(&ZA5);
        assert!(restored.restore_settings_for(revision, running));
        frames.push((name, Screen::fan(revision, &restored)));
    }
}

fn climate(frames: &mut Frames) {
    let mut unit = Humidifier::for_revision(Revision::Ca4V17);
    frames.push(("ca4-off", Screen::humidifier(&unit)));
    unit.write_numeric(2, 1, Value::Bool(true)).unwrap();
    for (name, humidity, water, fault) in [
        ("ca4-demand", Some(69), 96, 0),
        ("ca4-target", Some(70), 96, 0),
        ("ca4-empty", Some(48), 0, 0),
        ("ca4-fault", Some(48), 0, 3),
        ("ca4-missing", None, 96, 0),
    ] {
        unit.observe(Observations {
            relative_humidity_percent: humidity,
            temperature_tenths_celsius: Some(225),
            water_level: Some(water),
            fault_code: Some(fault),
            ..Observations::default()
        });
        frames.push((name, Screen::humidifier(&unit)));
    }
    unit.write_numeric(2, 5, Value::Int(2)).unwrap();
    frames.push(("ca4-manual", Screen::humidifier(&unit)));
}
