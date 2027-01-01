//! A synthetic companion on the byte-at-a-time MIIO link. Keep request
//! timing independent of per-board startup and report schedules.
use drv_pms::{Kind, Reading, encode};
use miot_session::{Frame, Link, Reports};
use purifier::{Appliance, Numeric, Polling};
use purifier_boards::BoardProfile;

pub struct Peer {
    pub unit: Appliance<Numeric>,
    pub inputs: Polling,
    pub link: Link,
    pub reports: Reports<Appliance<Numeric>>,
    pub now: u64,
    pub particle: Option<Reading>,
}

impl Peer {
    pub fn new(profile: &'static BoardProfile) -> Self {
        let unit = Appliance::with_segments(profile);
        let mut peer = Self {
            inputs: Polling::new(false),
            link: Link::new(unit.identity()),
            reports: Reports::new(&unit),
            unit,
            now: 0,
            particle: Some(Reading::new(Kind::H43, 12)),
        };
        assert!(peer.link.poll(0).unwrap().as_bytes().starts_with(b"model "));
        for _ in 0..3 {
            peer.line("ok").unwrap();
        }
        peer.line("offline");
        peer
    }
    pub fn line(&mut self, text: &str) -> Option<Frame> {
        text.bytes().chain(*b"\r").find_map(|byte| {
            self.inputs.service_radio(
                &mut self.link,
                &mut self.reports,
                Some(byte),
                self.now,
                &mut self.unit,
            )
        })
    }
    // The polled firmware services UART before drive_hz advances the
    // telemetry clock. The command starts on a live poll. Only its final
    // CR straddles the peer deadline, well within the reply timeout.
    pub fn finish_poll_at(
        &mut self,
        deadline: u64,
        command: &str,
        offset_ms: i32,
    ) -> Option<String> {
        self.advance(deadline - self.now - 2);
        assert_eq!(self.link.poll(self.now).unwrap().as_bytes(), b"get_down\r");
        for byte in format!("down {command}").bytes() {
            assert!(
                self.inputs
                    .service_radio(
                        &mut self.link,
                        &mut self.reports,
                        Some(byte),
                        self.now,
                        &mut self.unit
                    )
                    .is_none()
            );
        }
        if offset_ms >= 0 {
            self.advance(1); // Last control pass at T−1.
        }
        self.now = deadline.checked_add_signed(i64::from(offset_ms)).unwrap();
        let reply = self.line("");
        self.inputs.drive_hz(&mut self.unit, self.now, false, true);
        reply.map(|line| {
            self.line("ok");
            std::str::from_utf8(line.as_bytes()).unwrap().to_owned()
        })
    }
    pub fn local(&mut self) {
        if let Some(reading) = self.particle {
            for byte in encode(reading) {
                self.inputs
                    .sample_particles(&mut self.unit, self.now, Some(byte));
            }
        } else {
            self.inputs.sample_particles(&mut self.unit, self.now, None);
        }
    }
    pub fn advance(&mut self, ms: u64) -> u16 {
        let end = self.now + ms;
        let mut hz = 0;
        while self.now < end {
            self.now = (self.now + 100).min(end);
            self.unit.sample_feedback(self.now, 0);
            self.local();
            hz = self
                .unit
                .demand_rpm(self.now, &mut self.inputs, true)
                .map_or(0, purifier_core::profile::Rpm::whole_hz);
        }
        hz
    }
    #[track_caller]
    pub fn request(&mut self, line: &str) -> String {
        self.advance(200);
        assert_eq!(self.link.poll(self.now).unwrap().as_bytes(), b"get_down\r");
        let frame = self.line(&format!("down {line}")).unwrap();
        self.line("ok");
        std::str::from_utf8(frame.as_bytes()).unwrap().to_owned()
    }

    #[track_caller]
    pub fn ask(&mut self, line: &str, answer: &str) {
        assert_eq!(self.request(line), format!("result {answer}\r"), "{line}");
    }
}
