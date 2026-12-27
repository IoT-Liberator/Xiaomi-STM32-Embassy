//! A host dashboard. The dial shows a request or a sample, never shaft RPM.
use fan::{Demand, Fan, Mode, Oscillation};
use humidifier::{Decision, Humidifier};
use smartmi_link::{Dialect, Event, Properties, Revision, Value, code};

const WIND: &str = "#64edd0";
const WATER: &str = "#77d6ff";
const IDLE: &str = "#afc3d5";
const CAUTION: &str = "#ffc46b";
const FAULT: &str = "#ff907e";

pub struct Screen {
    revision: Revision,
    accent: &'static str,
    status: String,
    metric: &'static str,
    percent: Option<i32>,
    detail: String,
    fields: [(&'static str, String); 3],
}

fn integer(value: Value) -> i32 {
    let Value::Int(number) = value else {
        panic!("expected an integer")
    };
    number
}

impl Screen {
    pub fn fan(revision: Revision, fan: &Fan) -> Self {
        assert_eq!(revision.model(), fan.model());
        let read = |key: &str, service, property| match fan.model().dialect() {
            Dialect::Legacy => fan.read_legacy(key).unwrap(),
            Dialect::Numeric => fan.read_numeric(service, property).unwrap(),
        };
        let gear = integer(read("fan_level", 2, 2));
        let lock = match read("child_lock", 3, 1) {
            Value::Text("on") | Value::Bool(true) => "Locked",
            Value::Text("off") | Value::Bool(false) => "Unlocked",
            _ => panic!("unexpected lock flag"),
        };
        let timer = match integer(read("poweroff_time", 2, 10)) {
            0 => "Off".to_owned(),
            secs => format!("{:02}:{:02}", secs / 60, secs % 60),
        };
        let (accent, status, metric, detail, swing) = match fan.demand() {
            // Inspect the notification without consuming it from the live session.
            Demand::Off if fan.clone().take_event() == Some(Event::FanStalled) => (
                FAULT,
                "STALL",
                "SAVED SPEED",
                "Request cancelled".to_owned(),
                "Off".to_owned(),
            ),
            Demand::Off => (
                IDLE,
                "OFF",
                "SAVED SPEED",
                "Standby".to_owned(),
                "Off".to_owned(),
            ),
            Demand::On {
                mode, oscillation, ..
            } => {
                let mode = match mode {
                    Mode::Natural => "Natural",
                    Mode::Straight => "Straight",
                };
                let swing = match oscillation {
                    Oscillation::Off => "Off".to_owned(),
                    Oscillation::Enabled {
                        angle_degrees: Some(angle),
                    } => format!("{angle}°"),
                    Oscillation::Enabled {
                        angle_degrees: None,
                    } => "On".to_owned(),
                };
                (
                    WIND,
                    "ON",
                    "SET SPEED",
                    format!("{mode}  ·  Gear {gear}"),
                    swing,
                )
            }
        };
        Self {
            revision,
            accent,
            status: status.into(),
            metric,
            percent: Some(integer(read("speed_level", 6, 8))),
            detail,
            fields: [
                ("SWING", swing),
                ("OFF TIMER", timer),
                ("CONTROLS", lock.into()),
            ],
        }
    }

    pub fn humidifier(unit: &Humidifier) -> Self {
        let read = |service, property| match unit.read_numeric(service, property) {
            Ok(value) => Some(value),
            Err(code::FAILED) => None,
            Err(status) => panic!("bad gallery property {service}:{property} ({status})"),
        };
        let (accent, status) = match unit.decision() {
            Decision::Off => (IDLE, "OFF".into()),
            Decision::Unavailable => (CAUTION, "NO SAMPLE".into()),
            Decision::Fault(n) => (FAULT, format!("FAULT {n}")),
            Decision::Empty => (CAUTION, "EMPTY TANK".into()),
            Decision::AtTarget => (WIND, "AT TARGET".into()),
            Decision::Requested(_) => (WATER, "REQUESTED".into()),
        };
        let detail = match integer(read(2, 5).unwrap()) {
            0 => format!("Auto  ·  Target {}%", integer(read(2, 6).unwrap())),
            level => format!("Manual  ·  Level {level}"),
        };
        let water = read(2, 7).map_or_else(|| "—".into(), |v| format!("{} / 128", integer(v)));
        let room = match read(3, 7) {
            Some(Value::DecimalTenths(t)) => format!("{:.1} °C", f32::from(t) / 10.0),
            None => "—".to_owned(),
            _ => panic!("expected temperature in tenths"),
        };
        let power = match read(2, 1) {
            Some(Value::Bool(true)) => "On",
            Some(Value::Bool(false)) => "Off",
            _ => panic!("expected power state"),
        };
        Self {
            revision: Revision::Ca4V17,
            accent,
            status,
            metric: "ROOM HUMIDITY",
            percent: read(3, 9).map(integer),
            detail,
            fields: [
                ("ROOM TEMP", room),
                ("WATER", water),
                ("POWER", power.into()),
            ],
        }
    }
}

impl Screen {
    pub fn svg(&self) -> String {
        use Revision::*;
        let (device, version) = match self.revision {
            Ca4V17 => ("CA4", "0017"),
            Za3V13 => ("ZA3", "0013"),
            Za4V13 => ("ZA4", "0013"),
            Za4V14 => ("ZA4", "0014"),
            Za5V18 => ("ZA5", "0018"),
            Za5V24 => ("ZA5", "0024"),
        };
        let symbol = if self.revision == Ca4V17 {
            r#"<path fill-rule="evenodd" d="M0 -36C-5 -25 -26 -7 -26 6a26 26 0 0 0 52 0C26 -7 5 -25 0 -36ZM-15 3a3 3 0 0 1 4 3q0 8 9 11a3 3 0 0 1 -2 6q-13 -4 -13 -17q0 -2 2 -3Z"/>"#.to_string()
        } else {
            let mut rotor = String::from(r#"<circle r="7"/>"#);
            for angle in (0..360).step_by(60) {
                use std::fmt::Write;
                write!(rotor, r#"<path transform="rotate({angle})" d="M-5 -11C-15 -28 -6 -40 10 -37Q21 -35 15 -26Q9 -13 3 -10Z"/>"#).unwrap();
            }
            rotor
        };
        let Self {
            accent,
            status,
            metric,
            percent,
            detail,
            fields,
            ..
        } = self;
        let [(key1, field1), (key2, field2), (key3, field3)] = fields;
        // The visible three-quarter circle spans 300 of 400 SVG units.
        let arc = match percent {
            Some(p) if *p > 0 => format!(
                r#"
      <circle r="63.662" stroke="{accent}" stroke-dasharray="{} 400"/>"#,
                p * 3
            ),
            _ => String::new(),
        };
        let number = percent.map_or_else(|| "—".into(), |n| n.to_string());
        let (value, unit) = match percent {
            Some(n) => (
                format!("{n}%"),
                r#"<tspan dx="5" font-size="35" font-weight="400">%</tspan>"#,
            ),
            None => ("unavailable".into(), ""),
        };
        format!(
            include_str!("screen.svg.in"),
            device = device,
            version = version,
            status = status,
            metric = metric,
            value = value,
            detail = detail,
            key1 = key1,
            field1 = field1,
            key2 = key2,
            field2 = field2,
            key3 = key3,
            field3 = field3,
            accent = accent,
            arc = arc,
            symbol = symbol,
            number = number,
            unit = unit
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fan_boards::ZA3;

    #[test]
    fn stall_view_leaves_the_notification_for_the_radio() {
        let mut fan = Fan::new(&ZA3);
        fan.write_legacy("fan_level", Value::Int(2)).unwrap();
        fan.report_stall();
        let screen = Screen::fan(Revision::Za3V13, &fan);
        assert_eq!(screen.status, "STALL");
        assert_eq!(screen.percent, Some(35));
        assert_eq!(fan.take_event(), Some(Event::FanStalled));
        assert_eq!(Screen::fan(Revision::Za3V13, &fan).status, "OFF");
    }

    #[test]
    fn a_missing_reading_has_no_percentage_or_unit() {
        let unit = Humidifier::for_revision(Revision::Ca4V17);
        let screen = Screen::humidifier(&unit);
        assert_eq!(screen.percent, None);
        assert!(screen.svg().contains("ROOM HUMIDITY unavailable"));
    }
}
