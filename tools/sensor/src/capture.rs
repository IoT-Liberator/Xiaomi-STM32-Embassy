//! Export complete timestamped records, including unparsed sensor traffic.
//! Each GET must agree with the selected transaction and absolute byte cursor.
//! When the ring wraps it preserves whole records, so reading can resume at
//! the advertised first byte without stitching records across a gap.

use crate::{
    Result,
    lan::Properties,
    service::{Status, word},
};
use serde_json::{Value, json};
use std::time::Duration;

pub fn select(peer: &mut impl Properties, id: u32, action: u8, offset: u32) -> Result<()> {
    let mut command = id.to_le_bytes().to_vec();
    command.push(action);
    command.extend(offset.to_le_bytes());
    peer.write(45, &command)
}

#[derive(Default)]
struct Stream {
    offset: u32,
    pending: Vec<u8>,
    gap: bool,
}

impl Stream {
    fn gap_to(&mut self, id: u32, first: u32) {
        if self.offset < first {
            let from = self.offset - self.pending.len() as u32;
            println!("{}", json!({"id":id,"gap_from":from,"resume_at":first}));
            self.pending.clear();
            self.offset = first;
            self.gap = true;
        }
    }

    fn page(&mut self, status: &Status, bytes: &[u8]) -> Result<Vec<Value>> {
        if !(14..=60).contains(&bytes.len())
            || bytes.len() != 14 + usize::from(bytes[12])
            || word(bytes, 0) != status.id
        {
            return Err("invalid capture fragment or transaction".into());
        }
        let start = word(bytes, 4);
        let end = word(bytes, 8);
        let next = start
            .checked_add(u32::from(bytes[12]))
            .ok_or("invalid fragment range")?;
        let flags = bytes[13];
        if end < status.end
            || next > end
            || next <= self.offset
            || start < self.offset
            || (start > self.offset) != (flags & 1 != 0)
            || flags & !3 != 0
            || (flags & 2 != 0) != (next < end)
        {
            return Err("stale capture offset, length or flags".into());
        }
        self.gap_to(status.id, start);
        self.pending.extend(&bytes[14..]);
        self.offset = next;
        let mut records = Vec::new();
        while self.pending.len() >= 6 {
            let len = usize::from(self.pending[5]);
            if self.pending.len() < 6 + len {
                break;
            }
            let direction = ["rx", "tx", "control"]
                .get(self.pending[0] as usize)
                .ok_or("invalid record direction")?;
            records.push(
                json!({"id":status.id,"offset":self.offset-self.pending.len() as u32,
                "direction":direction,"at_ms":word(&self.pending,1),"length":len,
                "hex":hex::encode(&self.pending[6..6+len])}),
            );
            self.pending.drain(..6 + len);
        }
        Ok(records)
    }
}

pub fn export(peer: &mut impl Properties, mut status: Status) -> Result<()> {
    let mut stream = Stream::default();
    loop {
        stream.gap_to(status.id, status.first);
        while stream.offset < status.end {
            select(peer, status.id, 0, stream.offset)?;
            for row in stream.page(&status, &peer.read(44)?)? {
                println!("{row}");
            }
        }
        println!("{}", status.json());
        if !matches!(status.phase, 1 | 2 | 7) {
            if stream.gap || status.lost > 0 || !stream.pending.is_empty() {
                return Err("incomplete capture, see gap markers and loss counters".into());
            }
            return if status.phase == 3 {
                Ok(())
            } else {
                Err("operation did not complete successfully".into())
            };
        }
        // Fetch while recording, but leave replay slots for fragment selection.
        std::thread::sleep(Duration::from_millis(u64::from(
            status.remaining.clamp(200, 5000),
        )));
        let next = Status::get(peer, status.id)?;
        if next.end < stream.offset || next.op != status.op || next.first < status.first {
            return Err("stale capture status".into());
        }
        status = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drv_pms::LengthCheck;
    use particle_diagnostics::{Monitor, Origin};

    struct Fixture(Monitor, Origin);
    impl Fixture {
        fn capture() -> Self {
            let mut monitor = Monitor::new(LengthCheck::BothBytes, None);
            monitor.poll(0, true, false);
            assert!(monitor.write(1, Origin::Radio, 43, &[1, 0, 0, 0, 0, 0x60, 0xea]));
            Self(monitor, Origin::Radio)
        }

        fn query() -> Self {
            let mut monitor = Monitor::new(LengthCheck::BothBytes, None);
            monitor.poll(0, true, false);
            let origin = Origin::AuthorizedLocal { until_ms: 65000 };
            let command = [1, 0, 0, 0, 1, 0x60, 0xea, 0x11, 0x02, 0x0b, 0x07, 0xdb];
            assert!(monitor.write(1, origin, 43, &command));
            let packet = monitor.poll(2, true, false).write.unwrap();
            assert_eq!(packet.bytes(), &command[7..]);
            monitor.transmitted(3, true);
            Self(monitor, origin)
        }
    }
    impl Properties for Fixture {
        fn property(&mut self, piid: u16, value: Option<&[u8]>) -> Result<Value> {
            if let Some(data) = value {
                if !self.0.write(500, self.1, piid, data) {
                    return Err("unavailable".into());
                }
                return Ok(Value::Null);
            }
            let mut reply = [0; 60];
            let n = self.0.read(60001, piid, &mut reply);
            Ok(json!(hex::encode(&reply[..n])))
        }
    }

    #[test]
    fn reassemble_split_records_and_reject_cross_operation_pages() {
        let mut fixture = Fixture::query();
        fixture.0.receive(10, &[0x5a; 56]);
        fixture.0.receive(15, &[0x16, 2, 11, 7, 0xd6]);
        fixture.0.receive(20, &[0x43, 0x4d, 0]);
        let s = Status::get(&mut fixture, 1).unwrap();
        assert_eq!(s.phase, 2);
        assert!(Status::get(&mut fixture, 2).is_err());
        let mut stream = Stream::default();
        let page = fixture.read(44).unwrap();
        assert_eq!(page.len(), 60);
        let mut other = page.clone();
        other[0] = 2;
        assert!(stream.page(&s, &other).is_err());
        assert!(stream.page(&s, &page[..59]).is_err());
        let tx = stream.page(&s, &page).unwrap();
        assert_eq!(tx.len(), 1);
        assert_eq!(tx[0]["direction"], "tx");
        assert_eq!(tx[0]["hex"], "11020b07db");
        assert!(stream.page(&s, &page).is_err());
        assert!(select(&mut fixture, 2, 0, stream.offset).is_err());
        select(&mut fixture, 1, 0, stream.offset).unwrap();
        let mut rows = stream.page(&s, &fixture.read(44).unwrap()).unwrap();
        while stream.offset < s.end {
            select(&mut fixture, 1, 0, stream.offset).unwrap();
            rows.extend(stream.page(&s, &fixture.read(44).unwrap()).unwrap());
        }
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["hex"], "5a".repeat(56));
        assert_eq!(rows[1]["at_ms"], 15);
        assert_eq!(rows[1]["hex"], "16020b07d6");
        assert_eq!(rows[2]["hex"], "434d00");
        assert_eq!(stream.offset, s.end);
        assert!(stream.pending.is_empty());
    }

    #[test]
    fn all_sixty_synthetic_samples_survive_the_capture_window() {
        let mut fixture = Fixture::capture();
        let mut words = [0; 13];
        words[1..4].copy_from_slice(&[20, 80, 8]);
        let frame = drv_pms::encode(drv_pms::Reading::from_words(drv_pms::Kind::H44, words));
        for n in 0..60 {
            // The UART may wake once per byte. A sealed burst is stamped by
            // its last byte, even when the previous burst is still unread.
            for (i, byte) in frame.iter().enumerate() {
                fixture.0.receive(1 + n * 1000 + i as u64, &[*byte]);
            }
        }
        fixture.0.poll(60001, true, false);
        let s = Status::get(&mut fixture, 1).unwrap();
        assert_eq!((s.end, s.lost), (2280, 0));
        let mut stream = Stream::default();
        let mut count = 0;
        while stream.offset < s.end {
            select(&mut fixture, 1, 0, stream.offset).unwrap();
            for record in stream.page(&s, &fixture.read(44).unwrap()).unwrap() {
                assert_eq!(record["hex"], hex::encode(frame));
                assert_eq!(record["at_ms"], 32 + count * 1000);
                count += 1;
            }
        }
        assert_eq!(count, 60);
    }

    #[test]
    fn eviction_restarts_at_a_whole_record_and_marks_the_gap() {
        let mut fixture = Fixture::capture();
        fixture.0.receive(2, &[0x5a; 32]);
        fixture.0.receive(3, &[0x5a; 32]);
        let mut stream = Stream::default();
        let status = Status::get(&mut fixture, 1).unwrap();
        assert_eq!(
            stream
                .page(&status, &fixture.read(44).unwrap())
                .unwrap()
                .len(),
            1
        );
        assert!(!stream.pending.is_empty());
        select(&mut fixture, 1, 0, stream.offset).unwrap();
        for n in 0..200 {
            fixture.0.receive(3 + n, &[0xab; 32]);
        }
        let rows = stream.page(&status, &fixture.read(44).unwrap()).unwrap();
        assert!(stream.gap);
        assert_eq!(rows[0]["hex"], "ab".repeat(32));
        fixture.0.poll(60001, true, false);
        assert_eq!(Status::get(&mut fixture, 1).unwrap().phase, 5);
    }
}
