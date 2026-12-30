//! Ask the application for wire domains through the same UART the radio uses.
//! The probe only reads metadata, even when it asks about SET.
use crate::harness::unit::{both, MiioLink, Unit};

#[path = "../harness/particle_domains.rs"]
mod particle_domains;

pub fn range_queries_follow_the_sensor_without_changing_settings() {
    let mut unit = Unit::silent(Default::default());
    let ids = unit.ids();
    let (siid, piid) = ids.pm25;
    let get = format!("down range_get 91 62 {siid} {piid} 0");
    let set = format!("down range_get 91 62 {siid} {piid} 1");
    unit.run(3500);
    assert_eq!(unit.ask(&get), "result 91 62 -4004");
    assert_eq!(unit.get(91, 1), "1");
    assert_ne!(unit.get(91, 2).parse::<u16>().unwrap() & 512, 0);
    unit.on();
    let (ls, lp) = ids.light;
    let before = unit.get(ls, lp);
    assert_eq!(unit.ask("down range_get 91 62 3 4 2"), "result 91 62 -4005");
    assert_eq!(unit.ask(&set), "result 91 62 -4003");
    assert_eq!(
        unit.ask(&format!("down range_get 91 62 {ls} {lp} 1")),
        format!(r#"result 91 62 0 "1,{ls},{lp},1,0,2,1,0""#)
    );
    assert_eq!(unit.get(ls, lp), before);

    // Independent wire expectations, including the clamp before the extended
    // slot PM limit, and the different factory conversion of a 0x42 frame.
    for header in [0x44, 0x42, 0x43] {
        both!(unit, b => b.pms.borrow_mut().header = header);
        unit.run(5000);
        assert_eq!(unit.get(91, 14), format!(r#""H{header:02X}""#));
        let (min, max) = match (unit.id, header) {
            ("mb3", 0x42) => (0, 999),
            ("mb3", 0x44) => (0, 600),
            ("meb1" | "za1", 0x44) => (1, 600),
            ("za1", _) => (0, 600),
            _ => (0, 1000),
        };
        let expected = format!(r#"result 91 62 0 "1,{siid},{piid},0,{min},{max},1,0""#);
        assert_eq!(unit.ask(&get), expected);
        let sample = unit.get(siid, piid).parse::<u16>().unwrap();
        assert!((min..=max).contains(&sample));
        assert_eq!(unit.ask(&set), "result 91 62 -4003");
        assert_eq!(unit.ask(&get), expected);
        particle_domains::check(header, |command| unit.ask(&format!("down {command}")));
    }
}
