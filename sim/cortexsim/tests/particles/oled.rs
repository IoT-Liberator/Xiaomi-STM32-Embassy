//! The five board profiles with an MIIO link and service 91.
use crate::{
    dialogue::{Appliance, Session},
    harness::unit::{both, MiioLink, Setup, Unit},
    particle_uart::Peer,
};

impl Appliance for Unit {
    fn advance(&mut self, ms: u64) {
        self.run(ms);
    }
    fn now_ps(&mut self) -> u64 {
        both!(self, b => b.now_ps())
    }
    fn pm(&mut self) -> String {
        let (s, p) = self.ids().pm25;
        self.get(s, p)
    }
    fn running(&mut self) -> bool {
        self.clock() > 0
    }
    fn trip(&mut self) {
        self.door(true);
        for latency in 1..=50 {
            self.run(1);
            if self.clock() == 0 {
                eprintln!(
                    "Particle UART interlock: {} stop within {latency} ms",
                    self.id
                );
                break;
            }
        }
    }
}

pub fn attach(u: &mut Unit) -> Session<'_, Unit> {
    let peer = both!(u, b => Peer::replace(&mut b.devices, &b.pms, &[]));
    let pulse_ms = match u.id {
        "mb3" => Some(1000),
        "mb5" | "vb4" => Some(1100),
        _ => None,
    };
    Session {
        board: u,
        peer,
        pulse_ms,
    }
}
pub fn start(u: &mut Unit) -> Session<'_, Unit> {
    let s = attach(u);
    s.board.run(3500);
    assert_eq!(s.board.get(91, 1), "1");
    s.board.on();
    assert!(s.board.clock() > 0);
    assert!(s.peer.sent().is_empty());
    s.peer.clear();
    s
}
pub fn calibration_and_replacement() {
    let mut u = Unit::silent(Setup::default());
    let mut s = start(&mut u);
    s.calibration_and_replacement();
    assert_eq!(
        s.board.get(91, 13),
        "-4004",
        "kept a replaced module's serial"
    );
    assert_eq!(u.resets(), 0);
}
pub fn passive_and_silent() {
    let mut u = Unit::silent(Setup::default());
    let mut s = start(&mut u);
    // Let the factory 14 s readiness hold on the radio finish.
    s.board.run(9200);
    s.passive_and_silent();
    assert_eq!(u.resets(), 0);
}

/// Only a full-duration pulse releases this module. The UART remains
/// silent after the three replies and the complete E4 Wake transmission.
pub fn ignored_wake_requires_a_full_pulse() {
    use crate::particle_uart::measurement;
    let mut u = Unit::silent(Setup::default());
    let mut s = start(&mut u);
    s.send(&measurement(0x43, 0x80, 300));
    s.answer(115);
    s.board.run(2400);
    s.check_pulse();
    s.send(&measurement(0x43, 0x80, 115));
    assert_eq!(s.board.pm(), "100");
    assert_eq!(s.board.get(91, 13), r#""00000001000200030004""#);
    s.board.run(1500);
    s.check_pulse();
    assert!(s.board.running());
}

/// Sleep is a consequence of the sensor power schedule, not the name
/// of the fan mode. These four boards actually gate the sensor at Off.
pub fn sleep_precedes_power_down_and_wake_follows_enable() {
    use crate::particle_uart::{measurement, WAKE};
    let mut u = Unit::silent(Setup::default());
    let mut s = start(&mut u);
    let sample = measurement(0x43, 0x80, 115);
    s.send(&sample);
    s.answer(115);
    s.send(&sample);
    assert_eq!(s.board.pm(), "100");
    s.peer.clear();
    let (a, b) = s.board.ids().power;
    s.board.change(a, b, "false");
    s.board.run(3500);
    assert_eq!(s.peer.sent(), [0x43, 0x4d, 0xe4, 0, 0, 1, 0x74]);
    let edges = s.peer.transitions_ps();
    assert_eq!(edges.len(), 1);
    assert!(!edges[0].1);
    assert!(
        edges[0].0 >= s.peer.last_tx_ps(),
        "line fell before Sleep completed"
    );
    s.peer.clear();
    s.board.change(a, b, "true");
    s.board.run(250);
    assert_eq!(s.peer.sent(), WAKE);
    let edges = s.peer.transitions_ps();
    assert_eq!(edges.len(), 1);
    assert!(edges[0].1);
    assert!(
        edges[0].0 < s.peer.last_tx_ps(),
        "line stayed low during Wake"
    );
    s.send(&sample);
    assert_eq!(s.board.pm(), "100");
    s.board.run(1500);
    assert!(s.board.running());
    assert_eq!(s.peer.transitions_ps(), edges);

    // A report kept during the first 14 s must not postpone the fault
    // for another five seconds when there are no more measurements.
    let fault = |u: &mut Unit| u.get(91, 3).parse::<u32>().unwrap() & (1 << 2);
    s.board.run(9000);
    assert_eq!(s.board.pm(), "100");
    assert_eq!(fault(s.board), 0);
    s.board.run(4500);
    assert_ne!(fault(s.board), 0, "retained value concealed sensor silence");
    s.send(&sample);
    assert_eq!(fault(s.board), 0);
    assert_eq!(s.board.pm(), "100");
}
