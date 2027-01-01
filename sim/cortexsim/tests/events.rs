//! Factory contact notifications and the negotiated motor-fault mask.
//! Event addresses come from independent MIIO fixtures.

mod harness;
use cortexsim_purifier::miio::EventAnswer;
use harness::{
    image::{running_slot, slot_with_host},
    unit::{both, Board, MiioLink, Unit},
};

fn opening(u: &Unit) -> u32 {
    match u.id {
        "mb3" | "za1" => 2,
        "mb5" | "vb4" => 3,
        "meb1" => 4,
        _ => unreachable!("missing door event fixture for {}", u.id),
    }
}

fn door_level(u: &mut Unit, open: bool) {
    // Only these factory maps have a readable lower door level.
    let address = match u.id {
        "mb3" => (15, 5),
        "mb5" | "vb4" => (9, 6),
        _ => return,
    };
    u.wait_value(
        address.0,
        address.1,
        if open { "true" } else { "false" },
        1000,
        200,
    )
    .unwrap();
}

fn door_events(u: &mut Unit, since: u64) -> usize {
    let event = opening(u);
    u.host().events_since(9, event, since).len()
}

fn running() -> Unit {
    if harness::image::reference_board_id() == "mb3" {
        return Unit {
            id: "mb3",
            board: Board::Slot(Box::new(running_slot())),
        };
    }
    let mut u = Unit::running();
    u.establish();
    u
}

fn start() -> Unit {
    if harness::image::reference_board_id() == "mb3" {
        return Unit {
            id: "mb3",
            board: Board::Slot(Box::new(slot_with_host())),
        };
    }
    Unit::startup()
}

#[test]
fn door_event_is_reported_and_the_level_follows() {
    let mut s = running();
    let since = s.now_ms();
    s.door(true);
    let event = opening(&s);
    s.wait_event(9, event, 400, since).unwrap();
    door_level(&mut s, true);
    s.door(false);
    door_level(&mut s, false);
    s.run(600);
    assert_eq!(door_events(&mut s, since), 1, "one opening, one event");
}

/// The door opens and closes again within 3 ms, far less than the 200 ms
/// poll. The supervisor stops the fan at once; the host must still get
/// the opening. Several moments: at some the link happens to look
/// while the door is open.
#[test]
fn a_door_opening_shorter_than_the_link_poll_is_still_reported() {
    for later in [0, 11, 23, 37] {
        let mut s = running();
        s.run(later);
        let since = s.now_ms();
        s.door(true);
        s.run(3);
        s.door(false);
        s.run(5);
        assert_eq!(
            s.clock(),
            0,
            "the supervisor did not stop the fan for the short opening"
        );
        let event = opening(&s);
        s.wait_event(9, event, 400, since).unwrap();
    }
}

/// The door stays open across many supervisor steps and polls, then
/// closes: one event.
#[test]
fn a_sustained_opening_is_reported_exactly_once() {
    let mut s = running();
    let since = s.now_ms();
    s.door(true);
    let event = opening(&s);
    s.wait_event(9, event, 400, since).unwrap();
    s.run(1200);
    s.door(false);
    s.run(1200);
    assert_eq!(
        door_events(&mut s, since),
        1,
        "the opening was reported more than once"
    );
}

#[test]
fn a_door_already_open_at_link_up_gives_no_event() {
    let mut s = start();
    s.door(true);
    s.establish();
    s.run(1000);
    assert_eq!(door_events(&mut s, 0), 0, "unexpected initial door event");
    door_level(&mut s, true);
}

/// Stock gives an event three tries. A fitted door-level property remains readable.
#[test]
fn an_unanswered_door_event_is_sent_three_times_at_most() {
    let mut s = running();
    let event = opening(&s);
    s.host().event_answers.insert((9, event), EventAnswer::None);
    let since = s.now_ms();
    s.door(true);
    s.run(6000);
    assert_eq!(
        door_events(&mut s, since),
        3,
        "expected three tries of an unanswered event"
    );
    door_level(&mut s, true);
}

/// The supervisor's stall backoff and latch are bits 0 and 1 of 91:3;
/// entering the latch clears the backoff bit.
#[test]
fn stall_fault_reaches_the_fault_mask() {
    let mut s = running();
    s.run(300);
    let since = s.now_ms();
    both!(s, b => b.fan.borrow_mut().set_stalled(b.now_ps(), true));
    // Three runs of 5 to 7 s, 10 s apart.
    s.run(48_000);
    let masks: Vec<u32> = s
        .host()
        .values_since(91, 3, since)
        .iter()
        .map(|m| m.parse().unwrap())
        .collect();
    assert!(
        masks.iter().any(|m| m & 1 != 0),
        "stall bit missing from 91:3"
    );
    assert!(
        masks.iter().any(|m| m & 2 != 0),
        "latch bit missing from 91:3"
    );
    assert_eq!(
        masks.last().unwrap() & 3,
        2,
        "the latch did not clear the stall bit"
    );
}
