//! Contact edges, queued input and persistent settings can coincide.
use purifier_runtime::pass::{self, Adapter};

#[derive(Default)]
struct Fixture {
    observations: [u8; 2],
    seen: usize,
    requested: bool,
    events: Vec<&'static str>,
}

impl Adapter for Fixture {
    type Output = (bool, u8);

    fn restore(&mut self) {
        self.events.push("restore");
        self.requested = true;
    }

    fn contacts(&mut self) -> u8 {
        self.events.push("interlock");
        self.seen += 1;
        self.observations[self.seen - 1]
    }

    fn host(&mut self, open: u8) {
        self.events.push("host");
        self.requested = open == 0;
    }

    fn sensors(&mut self) {
        self.events.push("sensors");
    }

    fn operator(&mut self, _: u8) {
        self.events.push("local");
        self.requested = !self.requested;
    }

    fn apply(&mut self, open: u8) -> Self::Output {
        self.events.push("drive");
        (self.requested && open == 0, open)
    }
}

#[test]
fn no_command_or_later_sample_can_erase_a_brief_opening() {
    for (first, last) in [(0, 0), (1, 0), (0, 1), (2, 1), (1, 2)] {
        let mut unit = Fixture {
            observations: [first, last],
            ..Fixture::default()
        };
        let effect = pass::run(&mut unit);
        assert_eq!(effect, (false, first | last));
        assert_eq!(
            unit.events,
            [
                "restore",
                "interlock",
                "host",
                "sensors",
                "interlock",
                "local",
                "drive"
            ]
        );
    }
}
