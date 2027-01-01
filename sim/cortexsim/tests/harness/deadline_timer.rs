//! The 3H's supervisor deadline as its registers show it (docs/apps/purifier/motor-deadlines.md): TIM4
//! in one-pulse mode gates the fan clock of TIM5 through ITR2. A write watch on both timers
//! and TIM4's TRGO history show the feeds, stray count writes and gate stops.

use super::sim::SlotSim;

pub const TIM4: u32 = 0x4000_0800;
pub const TIM5: u32 = 0x4000_0C00;

/// Feeds, stray writes and gate stops of the deadline timer.
pub struct Deadline {
    pub log: Vec<(u64, u32, u32)>,
    since: u64,
}

#[derive(Debug)]
pub struct DeadlineStats {
    pub feeds: u64,
    pub last_feed_us: u64,
    pub stopped_count_writes: u64,
    pub gate_stops: u64,
}

impl Deadline {
    pub fn watch(s: &SlotSim) -> Self {
        s.b.mcu.sys.watch_writes(Some((TIM4, TIM5 + 0x400)));
        Deadline {
            log: vec![],
            since: s.b.mcu.now(),
        }
    }

    pub fn stats(&mut self, s: &SlotSim) -> DeadlineStats {
        let sys = &s.b.mcu.sys;
        self.log.extend(sys.take_watched_writes());
        let counting = |c: u64| sys.p.f4.trgo_at(4, c);
        let us = |c: u64| sys.p.f4.clocks.borrow().ns(c) / 1000;
        let mut st = DeadlineStats {
            feeds: 0,
            last_feed_us: 0,
            stopped_count_writes: 0,
            gate_stops: 0,
        };
        let mut last_feed = None;
        for &(c, a, v) in &self.log {
            if a == TIM4 + 0x24 {
                if counting(c) {
                    st.feeds += 1;
                    last_feed = Some(c);
                } else {
                    st.stopped_count_writes += 1;
                }
            }
            // A start counts as a feed too (CEN from 0 to 1).
            if a == TIM4 && v & 1 != 0 && !counting(c.saturating_sub(1)) {
                last_feed = Some(last_feed.map_or(c, |f: u64| f.max(c)));
            }
        }
        st.last_feed_us = last_feed.map_or(0, us);
        // Gate stops: TIM4 expiries (TRGO falls not caused by a CR1 write)
        // while the fan timer was enabled (CEN, CC2E, ARR != 0).
        let trgo = sys.p.f4.trgo.borrow()[4].clone();
        for &(c, level) in &trgo {
            if level || c < self.since {
                continue;
            }
            let software = self.log.iter().any(|&(w, a, _)| w == c && a == TIM4);
            if !software && tim5_enabled_at(&self.log, c) {
                st.gate_stops += 1;
            }
        }
        st
    }
}

/// TIM5's enable, replayed from the watched
/// writes (registers at their reset values before the first one).
pub fn tim5_enabled_at(log: &[(u64, u32, u32)], c: u64) -> bool {
    let (mut cr1, mut ccer, mut arr) = (0u32, 0u32, u32::MAX);
    for &(w, a, v) in log.iter().take_while(|w| w.0 <= c) {
        let _ = w;
        match a.wrapping_sub(TIM5) {
            0x00 => cr1 = v,
            0x20 => ccer = v,
            0x2C => arr = v,
            _ => {}
        }
    }
    cr1 & 1 != 0 && ccer & 0x10 != 0 && arr != 0
}

pub fn timer_enabled(s: &SlotSim) -> bool {
    s.read32(TIM5) & 1 != 0 && s.read32(TIM5 + 0x20) & 0x10 != 0 && s.read32(TIM5 + 0x2C) != 0
}
