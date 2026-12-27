//! Radio timing and report policy. A warmup value belongs only on the
//! notification channel. The display, control loop and GET use actual samples.
use super::{BoardProfile, Controller, Controls};
use miot_session::{Fields, Link, Query, ReportPlan, Schedule};
use purifier_core::RpmMeter;

#[derive(Clone)]
pub(super) struct Telemetry {
    pub cloud: bool,
    pub country: i32,
    meter: RpmMeter,
    pub rpm: u16,
    pub countdown: u32,
    pub last_countdown_set: u16,
    tick_seconds: u64,
    next_tick_ms: u64,
    pub warming: bool,
    snapshot: u32,
    next_snapshot_ms: u64,
    repeat_snapshot: bool,
    now_ms: u64,
}

impl Telemetry {
    pub fn new(board: &BoardProfile) -> Self {
        Self {
            cloud: false,
            country: 0,
            meter: RpmMeter::new(15),
            rpm: 0,
            countdown: 0,
            last_countdown_set: 0,
            tick_seconds: if board.controls == Controls::Indexed {
                10
            } else {
                2
            },
            next_tick_ms: u64::MAX,
            warming: board.report_warmup_ms != 0,
            snapshot: 0,
            repeat_snapshot: false,
            next_snapshot_ms: 0,
            now_ms: 0,
        }
    }
}

impl Controller {
    /// Bind the board's radio requests without changing the common session defaults.
    pub fn radio_link(&self) -> Link {
        let schedule = if self.indexed() {
            Schedule {
                poll_before_identity: true,
                poll_ms: self.board.poll_ms,
                startup: &[Query::Country],
                first_network_ms: 5100,
                network_interval_ms: 5000,
                ..Schedule::BASIC
            }
        } else {
            Schedule {
                startup: if self.board.request_country {
                    &[Query::Poll, Query::Mac, Query::Country]
                } else {
                    &[Query::Poll, Query::Mac]
                },
                poll_before_identity: false,
                poll_ms: self.board.poll_ms,
                first_network_ms: 2400,
                network_interval_ms: 2000,
                check_online: true,
                clock_interval_ms: 30_000,
            }
        };
        Link::with_schedule(self.identity(), schedule)
    }

    /// Count actual rising edges, including freewheeling after a stop. The
    /// command frequency is not feedback and cannot establish rotor motion.
    pub fn sample_feedback(&mut self, now_ms: u64, rising_edges: u32) {
        let radio = &mut self.telemetry;
        if let Some(rpm) = radio.meter.add(now_ms, rising_edges) {
            radio.rpm = rpm;
        }
        radio.now_ms = now_ms;
        radio.warming = now_ms < self.board.report_warmup_ms;
        if radio.countdown > 0 && now_ms >= radio.next_tick_ms {
            // Count down in whole steps on the controller clock.
            let step = radio.tick_seconds;
            let period = step * 1000;
            let ticks = 1 + (now_ms - radio.next_tick_ms) / period;
            radio.next_tick_ms += ticks * period;
            radio.countdown = radio
                .countdown
                .saturating_sub((ticks * step).min(u64::from(u32::MAX)) as u32);
        }
        if radio.cloud && now_ms >= radio.next_snapshot_ms {
            radio.snapshot = radio.snapshot.wrapping_add(1);
            radio.next_snapshot_ms = if radio.repeat_snapshot {
                now_ms + 3000
            } else {
                u64::MAX
            };
            radio.repeat_snapshot = false;
        }
    }

    pub(super) fn set_countdown(&mut self, value: u32) {
        let indexed = self.indexed();
        let radio = &mut self.telemetry;
        if radio.countdown == 0 {
            let period = radio.tick_seconds * 1000;
            radio.next_tick_ms = radio.now_ms - radio.now_ms % 1000 + period;
        }
        radio.countdown = value;
        if indexed {
            radio.last_countdown_set = value as u16;
        }
    }

    pub(super) fn reports_enabled(&self) -> bool {
        !self.indexed() || self.telemetry.cloud
    }

    pub(super) fn network(&mut self, connected: bool) {
        let indexed = self.indexed();
        let radio = &mut self.telemetry;
        if connected && !radio.cloud {
            if indexed {
                radio.snapshot = radio.snapshot.wrapping_add(1);
                radio.next_snapshot_ms = u64::MAX;
            } else {
                // Both 3C revisions publish twice when the cloud joins.
                radio.next_snapshot_ms = radio.now_ms + 6000;
                radio.repeat_snapshot = true;
            }
        }
        radio.cloud = connected;
    }

    pub(super) fn notifications(&self) -> Fields {
        if !self.reports_enabled() {
            &[]
        } else if self.indexed() {
            LITE
        } else {
            THREE_C
        }
    }

    pub(super) fn notification_plan(&self, confirmed: &Self) -> Option<ReportPlan> {
        if !self.reports_enabled() {
            return None;
        }
        let indexed = self.indexed();
        let snapshot =
            self.telemetry.cloud && self.telemetry.snapshot != confirmed.telemetry.snapshot;
        let mut plan = ReportPlan::changes(self.notifications());
        plan.event_first = indexed;
        if snapshot {
            // The snapshot is the shared prefix. Status and countdown
            // are sent on changes only.
            plan.include = if indexed {
                &LITE[..LITE.len() - 3]
            } else {
                &THREE_C[..THREE_C.len() - 1]
            };
        } else if self.settings.power && !confirmed.settings.power {
            if indexed {
                plan.include = &[(2, 2)];
                plan.follow_up = FILTER;
            } else {
                plan.include = &[(2, 4)];
            }
        }
        Some(plan)
    }
}

const FILTER: Fields = &[(4, 1), (4, 3), (4, 4)];
const THREE_C: Fields = &[
    (2, 1),
    (2, 4),
    (9, 3),
    (3, 4),
    (4, 1),
    (4, 3),
    (8, 1),
    (6, 1),
    (7, 1),
    (7, 2),
    (9, 4),
];
const LITE: Fields = &[
    (2, 1),
    (2, 4),
    (3, 4),
    (6, 1),
    (3, 7),
    (3, 1),
    (8, 1),
    (9, 11),
    (4, 1),
    (4, 3),
    (13, 2),
    (14, 1),
    (1, 5),
    (2, 2),
    (4, 4),
    (11, 4),
];
