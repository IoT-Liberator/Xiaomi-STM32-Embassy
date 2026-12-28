//! A service 91 read may run later than the control pass that selected demand.
#[path = "support/radio.rs"]
mod radio;
use radio::{OLED, Radio};

#[test]
fn demand_read_at_expiry_omits_the_last_external_winner_before_control_runs_again() {
    for profile in OLED {
        let mut r = Radio::new(profile);
        assert_eq!(r.get(1), "0 1");
        assert_eq!(r.get(50), "0 \"010818303c3f01\"");
        for (piid, packet) in [
            (53, "010000000100000000"),     // Open session 1.
            (51, "0100000002000000010001"), // ID 1 advertises PM2.5.
            (57, "010000000300000001"),     // Enable cooperative Auto.
            (52, "01000000040000000100010000000000e8030000010000fa00"), // 250 µg/m³ for 1 s.
        ] {
            assert_eq!(
                r.request(&format!("air_set 91 {piid} \"{packet}\"")),
                format!("result 91 {piid} 0\r")
            );
        }
        let expires = r.now + 1000;
        r.snap = r.app.control(r.now, 0, Default::default()).snapshot;
        let active = r.request("air_get 91 56");
        assert!(
            active.starts_with("result 91 56 0 \"010000000400000001010000"),
            "{profile:?} {active}"
        );
        r.snap = r.app.control(expires - 1, 0, Default::default()).snapshot;
        r.now = expires;
        assert_eq!(
            r.request("air_get 91 56"),
            "result 91 56 0 \"0100000004000000000000000000\"\r",
            "{profile:?}"
        );
        assert_eq!(r.now, expires);
    }
}
