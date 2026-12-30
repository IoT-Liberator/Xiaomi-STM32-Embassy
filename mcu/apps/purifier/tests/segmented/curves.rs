//! Conditional writes through the same parser as the installed radio.
use super::*;
fn line(unit: &mut Appliance<SegmentPanel>, command: &str) -> String {
    let id = unit.identity();
    let reply = miot_session::numeric::reply(command, unit, &id).unwrap();
    String::from_utf8(reply.as_bytes().to_vec()).unwrap()
}

#[test]
fn conditional_generation_guards_starts_and_stops() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        assert_eq!(
            line(&mut unit, "down get_properties 91 7"),
            "result 91 7 0 \"0,-,-\"\r"
        );
        unit.set_reset_cause(3);
        assert_eq!(
            line(&mut unit, "down get_properties 91 7"),
            "result 91 7 0 \"3,-,-\"\r"
        );
        let set = r#"down set_properties 91 31 "0,101,110,1,5""#;
        assert_eq!(line(&mut unit, set), "result 91 31 0\r");
        let get = "down get_properties 91 30";
        let initial = line(&mut unit, get);
        assert!(initial.contains(",101,110,1,5,"), "{initial}");
        let generation = initial.split(',').nth(2).unwrap();
        let start = format!("down set_properties 91 32 \"0,{generation},0,101,1\"");
        let stale = "result 91 32 -4006\r";
        unit.contact(true);
        assert_eq!(line(&mut unit, &start), stale);
        unit.contact(false);
        // Closing the contact cannot revive a start issued before it opened.
        assert_eq!(line(&mut unit, &start), stale);
        let generation = line(&mut unit, get).split(',').nth(2).unwrap().to_owned();
        let start = format!("down set_properties 91 32 \"0,{generation},0,101,1\"");
        assert_eq!(line(&mut unit, &start), "result 91 32 0\r");
        assert!(unit.settings().power);
        assert_eq!(line(&mut unit, &start), stale);
        let generation = line(&mut unit, get).split(',').nth(2).unwrap().to_owned();
        let off = format!("down set_properties 91 33 \"{generation},0,-\"");
        assert_eq!(line(&mut unit, &off), "result 91 33 0\r");
        assert!(!unit.settings().power);
        assert_eq!(line(&mut unit, &off), "result 91 33 -4006\r");
        unit.stall();
        let generation = line(&mut unit, get).split(',').nth(2).unwrap().to_owned();
        let on = format!("down set_properties 91 33 \"{generation},1,-\"");
        assert_eq!(line(&mut unit, &on), "result 91 33 -4006\r");
        assert!(!unit.settings().power);
    }
}
#[test]
fn set_accepts_one_bounded_curve_and_never_partially_decodes_a_token() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        let batch = r#"down set_properties 91 31 "0,41,98,-2,4" 91 31 "1,55,120,0,2""#;
        assert_eq!(line(&mut unit, batch), "result 91 31 0 91 31 -4005\r");
        let get = "down get_properties 91 30";
        let previous = line(&mut unit, get);
        for data in [
            "",
            "0,7,201,1,5",
            "1,0,100,0,4",
            "0,7,100,0,5,0",
            &format!("0,7,100,0,{}5", "0".repeat(96)),
        ] {
            let invalid = format!("down set_properties 91 31 \"{data}\"");
            assert_eq!(line(&mut unit, &invalid), "result 91 31 -4005\r");
            assert_eq!(line(&mut unit, get), previous);
        }
    }
}

#[test]
fn unchanged_operator_request_supersedes_a_pending_conditional_start() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        let before = line(&mut unit, "down get_properties 91 30");
        let generation = before.split(',').nth(2).unwrap();
        assert_eq!(
            line(&mut unit, "down set_properties 2 1 false"),
            "result 2 1 0\r"
        );
        let start = format!("down set_properties 91 33 \"{generation},1,-\"");
        assert_eq!(line(&mut unit, &start), "result 91 33 -4006\r");
        assert!(!unit.settings().power);
    }
}
