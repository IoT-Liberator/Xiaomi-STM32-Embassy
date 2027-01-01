//! A synthetic companion that waits for get_down and acknowledges each UART result.
use link_service::{FwVersion, Identity, LINE_OUT, Snapshot};
use product_inputs::BufferedModel;
use purifier::{Appliance, DEFAULTS};
use purifier_core::{Mode, Settings};
use purifier_profiles::Model;

pub const OLED: [BufferedModel; 5] = [
    Model::Mb3.expect_buffered(),
    Model::Meb1.expect_buffered(),
    Model::Mb5.expect_buffered(),
    Model::Vb4.expect_buffered(),
    Model::Za1.expect_buffered(),
];
pub struct Radio {
    pub app: Appliance,
    pub snap: Snapshot,
    pub now: u64,
}

impl Radio {
    pub fn new(model: BufferedModel) -> Self {
        let identity = Identity {
            fw: FwVersion::running(),
            ..Identity::default()
        };
        Self::with_identity(model, identity)
    }

    pub fn with_identity(model: BufferedModel, identity: Identity) -> Self {
        let mut app = Appliance::new(model, identity, 0);
        app.restore(Some(Settings {
            power: true,
            brightness: 1,
            mode: Mode::Auto,
            ..DEFAULTS
        }));
        let snap = app.control(0, 0, Default::default()).snapshot;
        Self { app, snap, now: 0 }
    }

    /// Keep polling through startup, queries and reports. The result belongs
    /// to the next get_down, including when a diagnostic operation is busy.
    pub fn request(&mut self, command: &str) -> String {
        let mut out = [0; LINE_OUT];
        let mut sent = false;
        for _ in 0..100 {
            let settings = self.app.settings();
            let line = self
                .app
                .link_mut()
                .poll_tx(self.now, settings, self.snap, &mut out);
            if let Some(line) = line {
                if line.starts_with(b"result ") {
                    assert!(sent);
                    self.app.receive(self.now, b"ok\r");
                    return String::from_utf8(line.to_vec()).unwrap();
                }
                if line == b"get_down\r" {
                    assert!(!sent);
                    self.app
                        .receive(self.now, format!("down {command}\r").as_bytes());
                    sent = true;
                    continue;
                }
                if line.starts_with(b"properties_changed 91 ") {
                    let report = std::str::from_utf8(line).unwrap();
                    for piid in report.split_ascii_whitespace().skip(2).step_by(3) {
                        assert!(
                            matches!(piid, "3" | "10" | "11" | "30"),
                            "unexpected report {report}"
                        );
                    }
                }
                self.app.receive(self.now, b"ok\r");
            }
            self.now += 20;
        }
        panic!("no result for {command}")
    }

    pub fn get(&mut self, piid: u16) -> String {
        let line = self.request(&format!("get_properties 91 {piid}"));
        line.strip_prefix(&format!("result 91 {piid} "))
            .unwrap()
            .trim_end()
            .to_owned()
    }
}
