//! The device side of the link: what it is waiting for, what it owes the host and what it has
//! reported. The caller feeds it bytes and asks it for lines; `docs/LINK_SERVICE.md` describes the
//! exchange.
//! `device/service91_hex.rs` validates the single-property hex transport for
//! particle diagnostics. The caller supplies origin and authorizes operations.

mod commissioning;
mod downlink;
mod factory;
mod receive;
mod schedule;
mod send;
mod service91_hex;
mod settle;

pub use commissioning::CommissioningAnswer;

use crate::profile::{self, Profile, Startup};
use crate::service91::Service91Report;
use crate::{
    BATCH_MAX, DeviceState, EVENT_QUEUE, HOST_GAP_MS, LINE_MAX, NetState, ORIGINAL_HOST_MS,
    PropertyWrite, QUERY_FIRST_MS, RESTORE_TRIES, TEXT_MAX, UpdateProgress,
};

#[derive(Clone, Copy)]
enum IdentityLine {
    Echo,
    Model,
    BleConfig,
    Version,
    Ready,
}

/// What follows an acknowledged identity line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum IdentityScope {
    /// The complete sequence selected by the product profile.
    Full,
    /// One line the ESP32 asked for with `MIIO_model_req` or `MIIO_mcu_version_req`.
    One,
}

#[derive(Clone, Copy)]
enum SentLine {
    /// `event_occured 91 1`: `ok` admits it, `error` refuses it.
    CommissioningAnswer,
    /// `properties_changed` of service 91.
    Service91Report,
    Echo,
    Model,
    Restore,
    BleConfig,
    Version,
    Report,
    Result,
    Event,
    Mac,
    Country,
    /// `net`: the reply is the network token.
    Net,
    /// `time posix`: the reply is the time in seconds, 0 when the ESP32 has none.
    Time,
}

#[derive(Clone, Copy)]
enum Wait {
    SentLine { kind: SentLine, deadline: u64 },
    Down { deadline: u64 },
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Await(Wait),
}

/// Progress of the oldest queued event. On radios that need OFF first,
/// allow one control pass for the contact latch and one report attempt.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EventStage {
    Queued,
    WaitingForOff,
    Sending,
}

// No heap here: the batch arrays stay inline, as in the stock MCU.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy)]
enum DueReply {
    None,
    Get {
        n: u8,
        id: [(u16, u16); BATCH_MAX],
    },
    /// One binary property, populated only for this GET.
    Hex {
        piid: u16,
        bytes: [u8; service91_hex::REPLY_MAX],
        len: u8,
    },
    Set {
        n: u8,
        prop: [PropertyWrite; BATCH_MAX],
        code: [i32; BATCH_MAX],
        settled: bool,
    },
    Action {
        siid: u16,
        aiid: u16,
        code: i32,
        settled: bool,
    },
    /// `error "command error" -5001`, the stock answer to an unknown `down`.
    Unknown,
}

/// Sans-I/O MIIO device. The caller owns the clock and the UART.
#[allow(clippy::struct_excessive_bools)]
pub struct Device {
    profile: &'static Profile,
    rx: [u8; LINE_MAX],
    rx_len: usize,
    discard: bool,
    /// The previous byte was CR. One following LF is part of that terminator.
    after_cr: bool,
    phase: Phase,
    owe: DueReply,
    /// Only true for a single reserved companion verb in the current poll.
    air_request: bool,
    /// The host acknowledged a line or answered a poll.
    exchanged: bool,
    started_ms: u64,
    factory_poll_at: u64,
    extended_poll_at: u64,
    version: Option<[u8; 4]>,
    /// The host read 91:1: service 91 is sent (`MIIO_EXTENSIONS.md` §2).
    extended: bool,
    /// The host has read 91:1 since this device was made.
    ever_armed: bool,
    /// Since when this host answers without a gap, and its last answer to a poll.
    ready_at: Option<u64>,
    heard_ms: u64,
    /// The host stopped answering with the extension since [`Device::take_extension_lost`].
    extension_lost: bool,
    /// Service 91 values the host acknowledged, and the ones on their way.
    service91_reported: Service91Report,
    service91_pending: Option<Service91Report>,
    service91_report_at: u64,
    /// Last time the service 91 values were compared with the reported ones.
    service91_report_checked: u64,
    /// No stock report before this after the host refused one.
    report_retry_at: u64,
    /// A refused stock report waits for [`Self::report_retry_at`].
    report_retry_owed: bool,
    /// A 91:30 report is owed (after an accepted 91:31).
    curve_owed: bool,
    /// Sends of the commissioning request so far; `None` when none is pending.
    commission: Option<u8>,
    commission_at: u64,
    commission_outcome: Option<CommissioningAnswer>,
    step: IdentityLine,
    /// Earliest time of the next identity line; each line is repeated until its `ok`.
    identity_at: u64,
    factory: factory::Reports,
    reported: Option<DeviceState>,
    pending_report: Option<DeviceState>,
    net: Option<NetState>,
    country: u16,
    /// Update percentages from `MIIO_net_change updating <n>`.
    progress: UpdateProgress,
    /// After `down update_fw` the device sends nothing until the reset: the stock bootloader,
    /// not the application, answers the sender.
    update: UpdateFw,
    /// `restore` sends left (the panel's network reset).
    restore_left: u8,
    announce: IdentityScope,
    /// `event_occured` lines owed, oldest first.
    events: [(u16, u16); EVENT_QUEUE],
    event_count: u8,
    event_stage: EventStage,
    /// Sends of the oldest event so far.
    event_sends: u8,
    /// First quoted value of the pending `set_properties`, and the index of its property.
    text: [u8; TEXT_MAX],
    text_len: u8,
    text_index: u8,
    /// The quoted value fitted in [`TEXT_MAX`].
    text_complete: bool,
    /// The query due at `time_at`.
    query: Query,
    /// Next query.
    time_at: u64,
}

/// Advance even if an optional radio query is unanswered.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Query {
    Mac,
    Country,
    Net,
    Time,
}

/// Progress of a MIIO `down update_fw`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum UpdateFw {
    None,
    /// Arrived; the caller has not taken it yet. The device is quiet.
    Requested,
    /// Taken by the caller. The device stays quiet.
    Taken,
}

impl Device {
    /// The device of a 3H. `version` is the four digits of `mcu_version`; a non-digit skips that
    /// line.
    #[must_use]
    pub fn new(now_ms: u64, version: [u8; 4]) -> Self {
        Self::with_profile(now_ms, version, &profile::MB3)
    }

    /// Current product binding.
    #[must_use]
    pub const fn profile(&self) -> &'static Profile {
        self.profile
    }

    fn first(startup: Startup) -> IdentityLine {
        match startup {
            Startup::VersionFirst { echo_off: true, .. } => IdentityLine::Echo,
            _ => IdentityLine::Model,
        }
    }

    /// Start a session for one statically selected product.
    pub fn with_profile(now_ms: u64, version: [u8; 4], profile: &'static Profile) -> Self {
        let version = version.iter().all(u8::is_ascii_digit).then_some(version);
        Self {
            rx: [0; LINE_MAX],
            rx_len: 0,
            discard: false,
            after_cr: false,
            phase: Phase::Idle,
            owe: DueReply::None,
            air_request: false,
            exchanged: false,
            started_ms: now_ms,
            factory_poll_at: now_ms,
            extended_poll_at: now_ms,
            version,
            extended: false,
            ever_armed: false,
            ready_at: None,
            heard_ms: 0,
            extension_lost: false,
            service91_reported: Service91Report::default(),
            service91_pending: None,
            service91_report_at: now_ms,
            service91_report_checked: 0,
            report_retry_at: 0,
            report_retry_owed: false,
            curve_owed: false,
            commission: None,
            commission_at: now_ms,
            commission_outcome: None,
            profile,
            step: Self::first(profile.startup),
            identity_at: now_ms,
            factory: factory::Reports::default(),
            reported: None,
            pending_report: None,
            net: None,
            country: 0,
            progress: UpdateProgress::new(),
            update: UpdateFw::None,
            restore_left: 0,
            announce: IdentityScope::Full,
            events: [(0, 0); EVENT_QUEUE],
            event_count: 0,
            event_stage: EventStage::Queued,
            event_sends: 0,
            text: [0; TEXT_MAX],
            text_len: 0,
            text_index: u8::MAX,
            text_complete: true,
            query: match profile.radio_info {
                profile::RadioInfo::Clock => Query::Net,
                profile::RadioInfo::Country => Query::Country,
                _ => Query::Mac,
            },
            time_at: if profile.notifications == profile::Notifications::Always {
                now_ms.saturating_add(QUERY_FIRST_MS)
            } else {
                now_ms
            },
        }
    }

    /// Whether the identity lines are through and the device polls.
    #[must_use]
    pub const fn ready(&self) -> bool {
        matches!(self.step, IdentityLine::Ready)
    }

    /// Whether the host read 91:1 and still answers: service 91 goes out.
    #[must_use]
    pub const fn extended(&self) -> bool {
        self.extended
    }

    /// Whether the host has completed an exchange since the start: acknowledged a line or
    /// answered a poll.
    #[must_use]
    pub const fn host_answered(&self) -> bool {
        self.exchanged
    }

    /// Whether a host with the extension went silent since the previous call.
    pub fn take_extension_lost(&mut self) -> bool {
        core::mem::take(&mut self.extension_lost)
    }

    fn peer_lost(&mut self) {
        // A replacement radio has no acknowledged property baseline.
        self.ready_at = None;
        self.factory.disconnect();
        self.reported = None;
        self.pending_report = None;
        if self.profile.notifications != profile::Notifications::Always {
            // The ESP32 can restart mid-update. Keep the display active
            // until the radio supplies its next network state. Updating
            // never grants permission to send cloud notifications.
            if self.net != Some(NetState::Updating) {
                self.net = None;
            }
            self.clear_notifications();
            self.query = Query::Net;
            self.time_at = 0;
        }
        if !self.extended {
            return;
        }
        self.extended = false;
        self.extension_lost = true;
        self.service91_reported = Service91Report::default();
        self.service91_pending = None;
        self.curve_owed = false;
        if self.commission.take().is_some() {
            self.commission_outcome = Some(CommissioningAnswer::Unanswered);
        }
    }

    /// Report 91:30 at the next chance (after an accepted 91:31).
    pub fn owe_curve_report(&mut self) {
        self.curve_owed = true;
    }

    /// Send `restore` to the ESP32 (panel network reset or factory reset), as the stock MCU
    /// does. Sent once the identification lines are through.
    pub fn request_restore(&mut self) {
        self.restore_left = RESTORE_TRIES;
    }

    /// Whether the host is one that knows `restore` as the reset of its network: it answers for
    /// [`ORIGINAL_HOST_MS`] and has never read 91:1. A host with the extension takes `restore` for
    /// a factory reset, also while it is quiet or has just started.
    #[must_use]
    pub fn is_original_host(&self, now_ms: u64) -> bool {
        !self.ever_armed
            && now_ms.saturating_sub(self.heard_ms) <= HOST_GAP_MS
            && self
                .ready_at
                .is_some_and(|since| now_ms.saturating_sub(since) >= ORIGINAL_HOST_MS)
    }

    /// Whether a `restore` is still to be sent or acknowledged.
    #[must_use]
    pub const fn restore_pending(&self) -> bool {
        self.restore_left > 0
    }

    /// Country encoded as two ASCII bytes, zero until a valid bare reply.
    #[must_use]
    pub const fn country_code(&self) -> u16 {
        self.country
    }

    fn publishes(&self) -> bool {
        self.profile.notifications == profile::Notifications::Always
            || self.extended
            || self.net == Some(NetState::Cloud)
    }

    fn clear_notifications(&mut self) {
        self.event_count = 0;
        self.event_sends = 0;
        self.event_stage = EventStage::Queued;
        self.report_retry_owed = false;
    }

    fn network_changed(&mut self, state: NetState) {
        let was_online = self.net == Some(NetState::Cloud);
        self.net = Some(state);
        if !self.publishes() {
            self.factory.disconnect();
            self.clear_notifications();
        }
        if state == NetState::Cloud && !was_online {
            if self.profile.notifications != profile::Notifications::Always {
                self.reported = None;
            }
            if self.query == Query::Time && self.profile.radio_info == profile::RadioInfo::Clock {
                self.time_at = 0;
            }
        }
    }

    /// Queue `event_occured <siid> <eiid>`, sent once the identification lines are through and
    /// repeated up to [`crate::EVENT_TRIES`] times until the ESP32 answers `ok`. `false` when the
    /// queue is full; the event is then lost.
    pub fn push_event(&mut self, siid: u16, eiid: u16) -> bool {
        if !self.publishes() {
            return false;
        }
        let Some(slot) = self.events.get_mut(usize::from(self.event_count)) else {
            return false;
        };
        *slot = (siid, eiid);
        self.event_count = self.event_count.saturating_add(1);
        true
    }

    /// Events still to be sent or acknowledged.
    #[must_use]
    pub const fn events_pending(&self) -> usize {
        self.event_count as usize
    }

    fn pop_event(&mut self) {
        let count = usize::from(self.event_count);
        if count == 0 {
            return;
        }
        self.events.copy_within(1..count, 0);
        self.event_count = self.event_count.saturating_sub(1);
        self.event_stage = EventStage::Queued;
        self.event_sends = 0;
    }

    /// Update progress reported with `updating <percent>`.
    #[must_use]
    pub const fn update_progress(&self) -> UpdateProgress {
        self.progress
    }

    /// Last stored network token.
    #[must_use]
    pub const fn network(&self) -> Option<NetState> {
        self.net
    }

    /// Take a `down update_fw` request. From that line on the device is quiet: it sends
    /// nothing and ignores input until the reset. The caller stops the fan and hands over to
    /// the stock bootloader, which answers the sender.
    pub fn take_update_request(&mut self) -> bool {
        if self.update == UpdateFw::Requested {
            self.update = UpdateFw::Taken;
            true
        } else {
            false
        }
    }

    /// Whether `down update_fw` silenced the device.
    #[must_use]
    pub const fn silenced_by_update(&self) -> bool {
        !matches!(self.update, UpdateFw::None)
    }

    /// Feed UART bytes.
    pub fn push(&mut self, now_ms: u64, bytes: &[u8]) {
        self.tick(now_ms);
        if self.silenced_by_update() {
            return;
        }
        for byte in bytes {
            self.ingest(now_ms, *byte);
        }
    }
}
