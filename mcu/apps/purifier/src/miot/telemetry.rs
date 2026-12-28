//! Radio timing and report policy. A warmup value belongs only on the
//! notification channel. The display, control loop and GET use actual samples.
use crate::{Appliance, BoardProfile, SegmentPanel};
use miot_session::{
    Fields, FollowUpPlan, FollowUpTiming, Link, MetadataCadence, PollConfirmation, Query,
    ReportPlan, Schedule, StartupPoll,
};
use purifier_core::RpmMeter;

#[derive(Clone)]
pub(crate) struct Telemetry {
    pub cloud: bool,
    pub country: i32,
    meter: RpmMeter,
    pub rpm: u16,
    pub countdown: u32,
    pub last_countdown_set: u16,
    tick_seconds: u64,
    next_tick_ms: u64,
    pub warming: bool,
    pub power_report_at_ms: u64,
    pub filter_contact_opened: bool,
    filter_after_poll: bool,
    snapshot: u32,
    next_snapshot_ms: u64,
    repeat_snapshot: bool,
    pub(super) now_ms: u64,
    particle_epoch: u32,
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
            tick_seconds: if board.protocol.properties == super::PropertyLayout::Indexed {
                10
            } else {
                2
            },
            next_tick_ms: u64::MAX,
            warming: board.protocol.report_warmup_ms != 0,
            power_report_at_ms: 0,
            filter_contact_opened: false,
            filter_after_poll: false,
            snapshot: 0,
            repeat_snapshot: false,
            next_snapshot_ms: 0,
            now_ms: 0,
            particle_epoch: 0,
        }
    }
}

impl Appliance<SegmentPanel> {
    /// Bind the board's radio requests without changing the common session defaults.
    pub fn radio_link(&self) -> Link {
        let schedule = if self.indexed() {
            Schedule {
                announce_ms: self.io.board.protocol.announce_ms,
                startup_poll: Some(StartupPoll {
                    first_ms: 50,
                    interval_ms: 510,
                }),
                poll_ms: self.io.board.protocol.poll_ms,
                startup: &[Query::Country],
                first_network_ms: 5150,
                network_interval_ms: 5100,
                metadata: Some(MetadataCadence {
                    poll_delay_ms: self.io.board.protocol.poll_ms,
                    clock_reply_ms: miio_device::REPLY_MS,
                    keep_scheduled_poll: true,
                }),
                ..Schedule::BASIC
            }
        } else {
            // The later 3C requests its region and checks the network more frequently.
            let (startup, first_network_ms, network_interval_ms): (&[_], _, _) =
                if self.io.board.protocol.request_country {
                    (&[Query::Poll, Query::Mac, Query::Country], 2530, 2000)
                } else {
                    (&[Query::Poll, Query::Mac], 2450, 2080)
                };
            Schedule {
                startup,
                announce_ms: self.io.board.protocol.announce_ms,
                poll_ms: self.io.board.protocol.poll_ms,
                first_network_ms,
                network_interval_ms,
                check_online: true,
                clock_interval_ms: 30_000,
                metadata: Some(MetadataCadence {
                    poll_delay_ms: 80,
                    clock_reply_ms: 100,
                    keep_scheduled_poll: false,
                }),
                report_poll_ms: Some(60),
                ..Schedule::BASIC
            }
        };
        Link::with_schedule(self.identity(), schedule)
    }

    /// Count actual rising edges, including freewheeling after a stop. The
    /// command frequency is not feedback and cannot establish rotor motion.
    pub fn sample_feedback(&mut self, now_ms: u64, rising_edges: u32) {
        let radio = &mut self.io.telemetry;
        if let Some(rpm) = radio.meter.add(now_ms, rising_edges) {
            radio.rpm = rpm;
        }
        radio.now_ms = now_ms;
        radio.warming = now_ms < self.io.board.protocol.report_warmup_ms;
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
                let repeat_ms = if self.io.board.protocol.request_country {
                    2940
                } else {
                    3100
                };
                now_ms.saturating_add(repeat_ms)
            } else {
                u64::MAX
            };
            radio.repeat_snapshot = false;
        }
    }

    pub(crate) fn set_countdown(&mut self, value: u32) {
        let indexed = self.indexed();
        let radio = &mut self.io.telemetry;
        if radio.countdown == 0 {
            let period = radio.tick_seconds * 1000;
            radio.next_tick_ms = radio.now_ms - radio.now_ms % 1000 + period;
        }
        radio.countdown = value;
        if indexed {
            radio.last_countdown_set = value as u16;
        }
    }

    pub(crate) fn reports_enabled(&self) -> bool {
        !self.indexed() || self.io.telemetry.cloud
    }

    pub(crate) fn schedule_power_report(&mut self, on: bool) {
        // The 4 Lite advertises a start after settling. The actual motor and
        // direct reads continue to follow the controller without this delay.
        let settle_ms = if !on && self.indexed() {
            20
        } else {
            self.io.board.protocol.power_on_report_ms
        };
        let radio = &mut self.io.telemetry;
        radio.power_report_at_ms = radio.now_ms.saturating_add(settle_ms);
        if on {
            radio.filter_after_poll = core::mem::take(&mut radio.filter_contact_opened);
        }
    }

    pub(crate) fn network(&mut self, connected: bool) {
        let indexed = self.indexed();
        let radio = &mut self.io.telemetry;
        if connected && !radio.cloud {
            if indexed {
                radio.snapshot = radio.snapshot.wrapping_add(1);
                radio.next_snapshot_ms = u64::MAX;
            } else {
                // Both 3C revisions publish twice when the cloud joins.
                let settle_ms = if self.io.board.protocol.request_country {
                    6100
                } else {
                    6000
                };
                radio.next_snapshot_ms = radio.now_ms.saturating_add(settle_ms);
                radio.repeat_snapshot = true;
            }
        }
        radio.cloud = connected;
    }

    /// An equal value from a replacement sensor or a new peer session still
    /// needs a report. Only a timely ACK advances the confirmed epoch.
    pub(crate) fn invalidate_particle_reports(&mut self) {
        self.io.telemetry.particle_epoch = self.io.telemetry.particle_epoch.wrapping_add(1);
    }

    pub(super) fn extension_active(&self) -> bool {
        self.io.extension_until > self.io.telemetry.now_ms
    }

    pub(crate) fn notifications(&self) -> Fields {
        let fields = if self.indexed() { LITE } else { THREE_C };
        let split = fields.len() - PARTICLE_FIELDS;
        match (self.reports_enabled(), self.extension_active()) {
            (false, false) => &[],
            (false, true) => &fields[split..],
            (true, false) => &fields[..split],
            (true, true) => fields,
        }
    }

    pub(crate) fn notification_plan(&self, confirmed: &Self) -> Option<ReportPlan> {
        let mut plan = ReportPlan::changes(self.notifications());
        if self.extension_active()
            && self.io.telemetry.particle_epoch != confirmed.io.telemetry.particle_epoch
        {
            plan.refresh_tail = PARTICLE_FIELDS as u8;
        }
        if !self.reports_enabled() {
            // Only the Lite protocol suppresses its factory prefix offline.
            plan.field_offset = (LITE.len() - PARTICLE_FIELDS) as u8;
            return self.extension_active().then_some(plan);
        }
        let indexed = self.indexed();
        let snapshot = self.io.telemetry.cloud
            && self.io.telemetry.snapshot != confirmed.io.telemetry.snapshot;
        plan.event_first = indexed;
        plan.idle_after_ms = Some(if self.settings().power != confirmed.settings().power {
            self.io.telemetry.power_report_at_ms
        } else {
            0
        });
        if snapshot {
            // The snapshot is the shared prefix. Status and countdown
            // are sent on changes only.
            plan.include = if indexed {
                &LITE[..LITE.len() - PARTICLE_FIELDS - 3]
            } else {
                &THREE_C[..THREE_C.len() - PARTICLE_FIELDS - 1]
            };
        } else if self.settings().power && !confirmed.settings().power {
            if indexed {
                plan.include = &[(2, 2)];
                plan.follow_up = Some(FollowUpPlan {
                    fields: FILTER,
                    timing: if self.io.telemetry.filter_after_poll {
                        FollowUpTiming::AfterDownlink(40)
                    } else {
                        FollowUpTiming::AfterAck(40)
                    },
                    // When a filter report falls in the initial poll window, the
                    // reference confirms the group again. Each frame has its own ACK.
                    confirmation: Some(PollConfirmation {
                        overlap_ms: 60,
                        interval_ms: 240,
                    }),
                });
            } else {
                plan.include = &[(2, 4)];
            }
        }
        Some(plan)
    }
}

const FILTER: Fields = &[(4, 1), (4, 3), (4, 4)];
// Keep the factory order as a prefix and append the same opt-in fields.
use miio_device::PARTICLE_REPORT_IDS;
const PARTICLE_FIELDS: usize = PARTICLE_REPORT_IDS.len();
macro_rules! reports {
    ($($field:expr,)*) => {&[$($field,)* PARTICLE_REPORT_IDS[0], PARTICLE_REPORT_IDS[1]]};
}
const THREE_C: Fields = reports![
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
const LITE: Fields = reports![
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
