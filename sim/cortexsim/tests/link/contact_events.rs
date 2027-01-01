//! Contact events on the transfer products. Elite sends 9:4 for the lower door.
//! Smartmi sends 9:2. The 4 and 4 Pro distinguish the lower door from the lid.
use crate::harness::unit::{Contact, MiioLink, Unit};
use firmware_scenarios::miio::EventAnswer;

fn opening(contact: Contact) -> Option<u32> {
    match (crate::harness::image::reference_board_id(), contact) {
        ("meb1", Contact::Door) => Some(4),
        ("za1", Contact::Door) => Some(2),
        ("mb5" | "vb4", Contact::Door) => Some(3),
        ("mb5" | "vb4", Contact::Lid) => Some(4),
        _ => unreachable!(),
    }
}

fn count(u: &mut Unit, since: u64, event: Option<u32>, expected: usize) {
    for e in 2..=4 {
        let n = if Some(e) == event { expected } else { 0 };
        assert_eq!(u.host().events_since(9, e, since).len(), n, "event 9:{e}");
    }
}

pub fn a_short_contact_pulse_stops_the_fan_and_reports_only_wired_events() {
    let mut u = Unit::new(Default::default());
    for &contact in Contact::fitted() {
        let event = opening(contact);
        for phase in [0, 11, 23, 37] {
            u.on();
            u.run(phase);
            assert!(u.clock() > 0);
            let since = u.now_ms();
            contact.set(&mut u, true);
            u.run(3);
            contact.set(&mut u, false);
            u.run(5);
            assert_eq!(u.clock(), 0, "fan running after pulse");
            u.run(1500);
            assert_eq!(u.get(2, 1), "false", "power after pulse");
            count(&mut u, since, event, 1);
            assert_eq!(u.clock(), 0);
        }
    }
}

pub fn a_contact_present_at_start_is_not_an_opening() {
    for &contact in Contact::fitted() {
        let mut u = Unit::startup();
        contact.set(&mut u, true);
        u.establish();
        u.run(2000);
        count(&mut u, 0, None, 0);
        if matches!(u.id, "mb5" | "vb4") {
            assert_eq!(
                u.get(9, 6),
                if contact == Contact::Lid {
                    "false"
                } else {
                    "true"
                }
            );
        }
        let (service, property) = u.ids().power;
        let _ = u.set(service, property, "true");
        u.run(1000);
        assert_eq!(u.clock(), 0, "boot-open contact admitted motor drive");
        assert_eq!(u.board.b.fan.borrow().run_episodes, 0);
        assert_eq!(u.get(service, property), "false");
        count(&mut u, 0, None, 0);
    }
}

pub fn an_unanswered_contact_event_gets_three_attempts() {
    for &contact in Contact::fitted() {
        let event = opening(contact);
        let mut u = Unit::running();
        // A stock host receives no offline events on Elite and Smartmi.
        // Confirm delivery of the cloud token with a subsequent power read.
        u.host().network = "cloud".into();
        u.host()
            .queue
            .push_back("down MIIO_net_change cloud".into());
        assert_eq!(u.get(2, 1), "true");
        u.host()
            .event_answers
            .insert((9, event.unwrap()), EventAnswer::None);
        let since = u.now_ms();
        contact.set(&mut u, true);
        u.run(6000);
        count(&mut u, since, event, 3);
        assert_eq!(u.get(2, 1), "false");
        assert_eq!(u.clock(), 0);
    }
}

/// A sustained opening is one event, even when it outlasts many polls.
/// A subsequent edge must get a fresh delivery, including on the upper lid.
pub fn a_sustained_contact_is_reported_once_and_rearms_after_closing() {
    for &contact in Contact::fitted() {
        let mut u = Unit::new(Default::default());
        let event = opening(contact);
        u.on();
        let since = u.now_ms();
        // The OEM contract reports openings while powered. The first
        // contact cancels power. Verify silence on the next edge, then
        // request power again and require a second notification.
        for (start, n) in [(false, 1), (false, 1), (true, 2)] {
            if start {
                u.on();
            }
            contact.set(&mut u, true);
            u.run(1500);
            assert_eq!(u.clock(), 0);
            count(&mut u, since, event, n);
            if matches!(u.id, "mb5" | "vb4") {
                assert_eq!(u.get(9, 6), (contact == Contact::Door).to_string());
            }
            contact.set(&mut u, false);
            u.run(1500);
            count(&mut u, since, event, n);
            assert_eq!(u.get(2, 1), "false");
            if matches!(u.id, "mb5" | "vb4") {
                assert_eq!(u.get(9, 6), "false");
            }
        }
        assert_eq!(u.resets(), 0);
    }
}

pub fn opening_arms_the_contact_edges() {
    // Independent MB5 reference: PB4 is EXTI4, PD2 is EXTI2, both open high.
    const DOOR: u32 = 1 << 4;
    const LID: u32 = 1 << 2;
    const LINE_MASK: u32 = DOOR | LID;
    const RISING: u32 = 0x4001_0408;
    const FALLING: u32 = 0x4001_040c;

    let mut u = Unit::startup();
    let sys = u.transfer().mcu.sys.clone();
    assert!(!sys.p.st.level(1, 4), "closed door");
    assert!(!sys.p.st.level(3, 2), "closed lid");
    u.establish();
    u.run(500);
    assert_eq!(sys.p.probe_read(&sys, RISING, 4) & LINE_MASK, DOOR | LID);
    assert_eq!(sys.p.probe_read(&sys, FALLING, 4) & LINE_MASK, 0);
}
