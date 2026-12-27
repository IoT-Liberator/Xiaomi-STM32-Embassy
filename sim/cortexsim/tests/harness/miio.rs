//! The companion on the MIIO link of a board: it sends commands and looks at what the
//! firmware answers and reports. The same for each kind of simulated board.

use cortexsim_purifier::miio::{tokens, MiioHost};

/// Verbs used by the simulated peer for ordinary MIIO traffic.
pub const REPORT: &str = "properties_changed";
pub const EVENT: &str = "event_occured";
pub const BLE_SET: &str = "ble_config set";

/// Build the same command for the candidate and original peers.
pub fn read_property(siid: u32, piid: u32) -> String {
    format!("down get_properties {siid} {piid}")
}

pub fn write_property(siid: u32, piid: u32, value: &str) -> String {
    format!("down set_properties {siid} {piid} {value}")
}

pub trait MiioLink {
    /// Run `ms` of virtual time.
    fn run(&mut self, ms: u64);
    fn host(&mut self) -> &mut MiioHost;
    fn now_ms(&self) -> u64;

    /// The first exchange must name the selected product and remain compatible
    /// with a host that has not probed service 91.
    fn check_startup(&mut self) {
        self.wait_line("get_down", 4000, 0).unwrap();
        let text = self.host().lines_since("", 0).join("\r");
        super::profile::assert_startup(&text);
    }

    /// Answer the next poll with `line`; the `result` line that follows within two seconds.
    #[track_caller]
    fn ask(&mut self, line: &str) -> String {
        let n = self.host().results.len();
        self.host().queue.push_back(line.into());
        for _ in 0..100 {
            self.run(20);
            if let Some(r) = self.host().results.get(n) {
                return r.1.clone();
            }
        }
        let host = self.host();
        let tail: Vec<_> = host.lines.iter().rev().take(12).rev().collect();
        let sent: Vec<_> = host.sent.iter().rev().take(8).rev().collect();
        panic!("no result for {line:?} within 2000 ms; last lines {tail:?}; sent {sent:?}");
    }
    /// The value as text, or the code if it is not 0.
    #[track_caller]
    fn get(&mut self, siid: u32, piid: u32) -> String {
        let r = self.ask(&read_property(siid, piid));
        let t = tokens(&r.split(' ').skip(1).collect::<Vec<_>>());
        if t[2] == "0" {
            t[3].clone()
        } else {
            t[2].clone()
        }
    }
    /// The code of the answer, 0 for a value that was taken.
    #[track_caller]
    fn set(&mut self, siid: u32, piid: u32, value: &str) -> i64 {
        let r = self.ask(&write_property(siid, piid, value));
        r.split(' ').nth(3).unwrap().parse().unwrap()
    }
    /// Require the device to accept a property write.
    #[track_caller]
    fn change(&mut self, siid: u32, piid: u32, value: &str) {
        assert_eq!(self.set(siid, piid, value), 0, "{siid}:{piid} {value} refused");
    }
    /// Read `siid piid` every `every` ms until it equals `expected`. How long that took.
    fn wait_value(&mut self, siid: u32, piid: u32, expected: &str, limit: u64, every: u64) -> Result<u64, String> {
        let t0 = self.now_ms();
        let mut last = String::new();
        while self.now_ms() - t0 <= limit {
            last = self.get(siid, piid);
            if last == expected {
                return Ok(self.now_ms() - t0);
            }
            self.run(every);
        }
        Err(format!("{siid}:{piid} is {last:?}, not {expected:?}, after {limit} ms"))
    }
    /// The time of the first such event after `since`.
    fn wait_event(&mut self, siid: u32, eiid: u32, limit: u64, since: u64) -> Result<u64, String> {
        let mut waited = 0;
        loop {
            if let Some(&t) = self.host().events_since(siid, eiid, since).first() {
                return Ok(t);
            }
            if waited >= limit {
                return Err(format!("event {siid} {eiid} missing within {limit} ms"));
            }
            self.run(20);
            waited += 20;
        }
    }
    /// The first line after `since` that begins with `prefix`.
    fn wait_line(&mut self, prefix: &str, limit: u64, since: u64) -> Result<String, String> {
        let mut waited = 0;
        loop {
            if let Some(l) = self.host().lines_since(prefix, since).first() {
                return Ok(l.clone());
            }
            if waited >= limit {
                return Err(format!("no {prefix:?} line within {limit} ms"));
            }
            self.run(20);
            waited += 20;
        }
    }
    /// The first poll, then the probe of service 91.
    #[track_caller]
    fn establish(&mut self) {
        self.wait_line("get_down", 4000, 0).unwrap();
        assert_eq!(self.get(91, 1), "1", "the probe of service 91");
    }
}
