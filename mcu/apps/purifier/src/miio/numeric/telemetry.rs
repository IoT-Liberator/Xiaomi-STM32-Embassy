//! Radio timing and report policy. A warmup value belongs only on the
//! notification channel. The display, control loop and GET use actual samples.
use crate::numeric::Projection;
use crate::{Appliance, Numeric};
use miot_session::{
    Fields, FollowUpPlan, FollowUpTiming, Link, MetadataCadence, PollConfirmation, Query,
    ReportPlan, Schedule, StartupPoll,
};
use purifier_profiles::numeric::{address, direct, indexed};

#[derive(Clone, Copy)]
pub(crate) struct Telemetry {
    pub cloud: bool,
    /// Read-only snapshot for an ordinary GET. Polling owns the source set.
    pub filter_has_carbon: bool,
    pub country: i32,
    /// A replay can supply raw edges without booting the motor. On the MCU
    /// MotorLoop owns the sole meter, outside every cloned radio snapshot.
    #[cfg(not(target_os = "none"))]
    replay_meter: purifier_core::RpmMeter,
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
    repeat_ms: Option<u16>,
    pub(crate) now_ms: u64,
    particle_epoch: u32,
}

impl Telemetry {
    pub fn new(
        profile: &purifier_profiles::numeric::ProtocolProfile,
        _pulses_per_rev: u32,
    ) -> Self {
        Self {
            cloud: false,
            filter_has_carbon: true,
            country: 0,
            #[cfg(not(target_os = "none"))]
            replay_meter: purifier_core::RpmMeter::new(_pulses_per_rev),
            rpm: 0,
            countdown: 0,
            last_countdown_set: 0,
            tick_seconds: if profile.properties == super::PropertyLayout::Indexed {
                10
            } else {
                2
            },
            next_tick_ms: u64::MAX,
            warming: profile.report_warmup_ms != 0,
            power_report_at_ms: 0,
            filter_contact_opened: false,
            filter_after_poll: false,
            snapshot: 0,
            repeat_ms: None,
            next_snapshot_ms: 0,
            now_ms: 0,
            particle_epoch: 0,
        }
    }
}

impl<B: Projection> Appliance<Numeric<B>> {
    /// Bind the board's radio requests without changing the common session defaults.
    pub fn radio_link(&self) -> Link {
        let profile = self.io.protocol();
        let mut schedule = Schedule {
            announce_ms: profile.announce_ms,
            poll_ms: profile.poll_ms,
            first_network_ms: profile.first_network_ms.into(),
            network_interval_ms: profile.network_interval_ms.into(),
            ..Schedule::BASIC
        };
        if self.indexed() {
            schedule.startup_poll = Some(StartupPoll {
                first_ms: indexed::FIRST_POLL_MS,
                interval_ms: indexed::EARLY_POLL_MS,
            });
            schedule.startup = &[Query::Country];
            schedule.metadata = Some(MetadataCadence {
                poll_delay_ms: profile.poll_ms,
                clock_reply_ms: miio_device::REPLY_MS,
                keep_scheduled_poll: true,
            });
        } else {
            schedule.startup = if profile.request_country {
                &[Query::Poll, Query::Mac, Query::Country]
            } else {
                &[Query::Poll, Query::Mac]
            };
            schedule.check_online = true;
            schedule.clock_interval_ms = direct::CLOCK_INTERVAL_MS;
            schedule.metadata = Some(MetadataCadence {
                poll_delay_ms: direct::METADATA_POLL_MS,
                clock_reply_ms: direct::CLOCK_REPLY_MS,
                keep_scheduled_poll: false,
            });
            schedule.report_poll_ms = Some(direct::REPORT_POLL_MS);
        }
        Link::with_schedule(self.identity(), schedule)
    }

    /// Host replay helper for radio traces with raw rising-edge counts.
    #[cfg(not(target_os = "none"))]
    pub fn sample_feedback(&mut self, now_ms: u64, rising_edges: u32) {
        if let Some(rpm) = self.io.telemetry.replay_meter.add(now_ms, rising_edges) {
            self.io.telemetry.rpm = rpm;
        }
        self.advance_telemetry(now_ms);
    }

    /// Both the UART and the control pass can reach the silence deadline
    /// first. Cancel the previous Identify before accepting a new downlink.
    pub(in crate::miio) fn observe_time(&mut self, now_ms: u64) {
        self.io.telemetry.now_ms = now_ms;
        if now_ms.saturating_sub(self.io.host_seen_ms) >= miio_device::PEER_LOST_MS {
            self.io.panel.identify = link_service::Identify::OFF;
            self.io.panel.identify_chirp = false;
        }
    }

    /// Update the radio schedule independently of a completed RPM window.
    pub(crate) fn advance_telemetry(&mut self, now_ms: u64) {
        self.observe_time(now_ms);
        let warmup_ms = self.io.protocol().report_warmup_ms;
        let radio = &mut self.io.telemetry;
        radio.warming = now_ms < warmup_ms;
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
            radio.next_snapshot_ms = radio
                .repeat_ms
                .take()
                .map_or(u64::MAX, |ms| now_ms.saturating_add(ms.into()));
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
            indexed::POWER_OFF_REPORT_MS
        } else {
            self.io.protocol().power_on_report_ms
        };
        let radio = &mut self.io.telemetry;
        radio.power_report_at_ms = radio.now_ms.saturating_add(settle_ms);
        if on {
            radio.filter_after_poll = core::mem::take(&mut radio.filter_contact_opened);
        }
    }

    pub(crate) fn network(&mut self, connected: bool) {
        let cloud_snapshot = self.io.protocol().cloud_snapshot_ms;
        let radio = &mut self.io.telemetry;
        if connected && !radio.cloud {
            if let Some((settle, repeat)) = cloud_snapshot {
                radio.next_snapshot_ms = radio.now_ms.saturating_add(settle.into());
                radio.repeat_ms = Some(repeat);
            } else {
                radio.snapshot = radio.snapshot.wrapping_add(1);
                radio.next_snapshot_ms = u64::MAX;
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
        let fields = self.report_schema();
        let split = fields.len() - EXTENSION_FIELDS;
        match (self.reports_enabled(), self.extension_active()) {
            (false, false) => &[],
            (false, true) => &fields[split..],
            (true, false) => &fields[..split],
            (true, true) => fields,
        }
    }

    fn report_schema(&self) -> Fields {
        match (self.indexed(), self.has_display()) {
            (false, true) => DIRECT_RPM_FIELDS,
            (true, true) => INDEXED_FIELDS,
            (false, false) => &HEADLESS_DIRECT_FIELDS,
            (true, false) => &HEADLESS_INDEXED_FIELDS,
        }
    }

    pub(crate) fn notification_plan(&self, confirmed: &Self) -> Option<ReportPlan> {
        let mut plan = ReportPlan::changes(self.notifications());
        let schema = self.report_schema();
        if self.extension_active()
            && self.io.telemetry.particle_epoch != confirmed.io.telemetry.particle_epoch
        {
            plan.refresh_tail = PARTICLE_FIELDS as u8;
        }
        if !self.reports_enabled() {
            // Only the Lite protocol suppresses its factory prefix offline.
            plan.field_offset = (schema.len() - EXTENSION_FIELDS) as u8;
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
            let change_only = if indexed { 3 } else { 1 };
            plan.include = &schema[..schema.len() - EXTENSION_FIELDS - change_only];
        } else if self.settings().power && !confirmed.settings().power {
            if indexed {
                plan.include = &[address::FAULT];
                plan.follow_up = Some(FollowUpPlan {
                    fields: FILTER,
                    timing: if self.io.telemetry.filter_after_poll {
                        FollowUpTiming::AfterDownlink(indexed::FILTER_DELAY_MS)
                    } else {
                        FollowUpTiming::AfterAck(indexed::FILTER_DELAY_MS)
                    },
                    // When a filter report falls in the initial poll window, the
                    // reference confirms the group again. Each frame has its own ACK.
                    confirmation: Some(PollConfirmation {
                        overlap_ms: indexed::FILTER_OVERLAP_MS,
                        interval_ms: indexed::FILTER_REPEAT_MS,
                    }),
                });
            } else {
                plan.include = &[address::MODE];
            }
        }
        Some(plan)
    }
}

const FILTER: Fields = &[
    address::FILTER_LIFE,
    address::FILTER_HOURS,
    address::FILTER_DAYS,
];
// Keep the factory order as a prefix and append the same opt-in fields.
use miio_device::PARTICLE_REPORT_IDS;
const PARTICLE_FIELDS: usize = PARTICLE_REPORT_IDS.len();
const EXTENSION_FIELDS: usize = PARTICLE_FIELDS + 2;
macro_rules! reports {
    ($($field:expr,)*) => {
        &[
            $($field,)*
            (miio_device::EXTENSION_SERVICE, 3),
            (miio_device::EXTENSION_SERVICE, 30),
            PARTICLE_REPORT_IDS[0],
            PARTICLE_REPORT_IDS[1],
        ]
    };
}
const DIRECT_RPM_FIELDS: Fields = reports![
    address::POWER,
    address::MODE,
    address::FAVORITE_RPM,
    address::PM25,
    address::FILTER_LIFE,
    address::FILTER_HOURS,
    address::CHILD_LOCK,
    address::BUZZER,
    address::DISPLAY_ENABLE,
    address::DIRECT_BRIGHTNESS,
    address::DIRECT_COUNTDOWN,
];
const INDEXED_FIELDS: Fields = reports![
    address::POWER,
    address::MODE,
    address::PM25,
    address::BUZZER,
    address::TEMPERATURE,
    address::HUMIDITY,
    address::CHILD_LOCK,
    address::FAVORITE_LEVEL,
    address::FILTER_LIFE,
    address::FILTER_HOURS,
    address::INDEXED_BRIGHTNESS,
    address::UNITS,
    (1, 5),
    address::FAULT,
    address::FILTER_DAYS,
    address::INDEXED_COUNTDOWN,
];

// Both layouts advertise two display controls. Derive compact schemas from
// the same order so display fields cannot leave holes in report ACK bits.
const HEADLESS_DIRECT_FIELDS: [(u16, u16); DIRECT_RPM_FIELDS.len() - 2] =
    without_display(DIRECT_RPM_FIELDS);
const HEADLESS_INDEXED_FIELDS: [(u16, u16); INDEXED_FIELDS.len() - 2] =
    without_display(INDEXED_FIELDS);

const fn without_display<const N: usize>(fields: Fields) -> [(u16, u16); N] {
    let mut output = [(0, 0); N];
    let mut input = 0;
    let mut kept = 0;
    while input < fields.len() {
        let address = fields[input];
        if !super::display_property(address) {
            output[kept] = address;
            kept += 1;
        }
        input += 1;
    }
    assert!(kept == N);
    output
}
