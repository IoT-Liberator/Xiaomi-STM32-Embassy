//! Independent expectations for the pinned UART experiment, one entry per selector.
//! Packet plans contain the observed wire timing. Firmware profiles are the
//! subject of these checks and must not supply the expected values.
use super::uart::{polls::Cadence, reports::Plan, timing::*};

pub(super) type Address = (u32, u32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preamble {
    None,
    EchoOff,
    EarlyPoll,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BleOrder {
    BeforeVersion,
    AfterVersion,
}

#[derive(Clone, Copy)]
pub(super) enum Metadata {
    None,
    Mac,
    Country,
    MacAndCountry,
}

impl Metadata {
    pub(super) fn mac(self) -> bool {
        matches!(self, Self::Mac | Self::MacAndCountry)
    }

    pub(super) fn country(self) -> bool {
        matches!(self, Self::Country | Self::MacAndCountry)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ClockRequest {
    None,
    Bare,
    PosixWhenCloud,
}

impl ClockRequest {
    pub(super) fn required(self, cloud: bool) -> bool {
        match self {
            Self::None => false,
            Self::Bare => true,
            Self::PosixWhenCloud => cloud,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ContactOrder {
    DoorBeforeOff,
    OffBeforeDoor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExtraNotifications {
    None,
    Climate,
    Favorite,
}

pub(super) struct Notifications {
    pub(super) offline: bool,
    pub(super) door_event: &'static str,
    pub(super) contact_order: ContactOrder,
    pub(super) extra: ExtraNotifications,
}

#[derive(Clone, Copy)]
struct NetworkTiming {
    offline: u32,
    cloud: u32,
}

impl NetworkTiming {
    const fn new(offline: u32, cloud: u32) -> Self {
        Self { offline, cloud }
    }

    fn at(self, cloud: bool) -> u32 {
        if cloud {
            self.cloud
        } else {
            self.offline
        }
    }
}

#[derive(Clone, Copy)]
enum OriginalOpening {
    Stops,
    IdleClock {
        version: &'static str,
        hz: u32,
        transition_ms: NetworkTiming,
    },
    BriefThreeHz {
        version: &'static str,
        duration_ms: NetworkTiming,
        cloud_previous_hz_ms: u32,
    },
}

pub(super) struct StopExpectation {
    pub(super) first_zero_ms: u32,
    pub(super) idle_hz: u32,
    pub(super) idle_transition_ms: u32,
    pub(super) initial_three_hz_ms: u32,
}

impl StopExpectation {
    const fn stopped(first_zero_ms: u32) -> Self {
        Self {
            first_zero_ms,
            idle_hz: 0,
            idle_transition_ms: 0,
            initial_three_hz_ms: 0,
        }
    }
}

pub(super) const CANDIDATE_STOP: StopExpectation = StopExpectation::stopped(1);

pub(super) struct Expectations {
    pub(super) power: Address,
    pub(super) pm: Address,
    pub(super) ble_product: &'static str,
    pub(super) ble_order: BleOrder,
    pub(super) preamble: Preamble,
    pub(super) metadata: Metadata,
    pub(super) clock_request: ClockRequest,
    pub(super) original_auto_ota: bool,
    pub(super) notifications: Notifications,
    pub(super) original_door_ack_suffix: Option<&'static str>,
    pub(super) queries: &'static [(Address, i32)],
    pub(super) idle_polls: Cadence,
    pub(super) running_polls: Cadence,
    pub(super) offline_reports: Plan,
    pub(super) cloud_reports: Plan,
    pub(super) motor_sweep: Option<MotorSweep>,
    // Clock at PM2.5 = 74 after 18 s, measured in whole timer Hz.
    pub(super) original_auto_hz: u32,
    // Candidate targets interpolate 19/45 of the 55–100 segment, then
    // use each timer's physical prescaler and divider.
    pub(super) candidate_auto_hz: u32,
    original_stop_ms: NetworkTiming,
    original_opening: OriginalOpening,
}

impl Expectations {
    pub(super) fn idle_hz(&self, version: &str, original: bool) -> u32 {
        match self.original_opening {
            OriginalOpening::IdleClock {
                version: pinned,
                hz,
                ..
            } if original && version == pinned => hz,
            _ => 0,
        }
    }

    pub(super) fn original_stop(&self, version: &str, cloud: bool) -> StopExpectation {
        // First 1 ms sample at idle in this fixed trace. The original loop
        // phase varies by image, so this is a regression fingerprint.
        let mut stop = StopExpectation::stopped(self.original_stop_ms.at(cloud));
        stop.idle_hz = self.idle_hz(version, true);
        match self.original_opening {
            OriginalOpening::IdleClock {
                version: pinned,
                transition_ms,
                ..
            } if version == pinned => stop.idle_transition_ms = transition_ms.at(cloud),
            OriginalOpening::BriefThreeHz {
                version: pinned,
                duration_ms,
                ..
            } if version == pinned => stop.initial_three_hz_ms = duration_ms.at(cloud),
            _ => {}
        }
        stop
    }

    pub(super) fn original_previous_hz_ms(&self, cloud: bool) -> u32 {
        match self.original_opening {
            OriginalOpening::BriefThreeHz {
                cloud_previous_hz_ms,
                ..
            } if cloud => cloud_previous_hz_ms,
            _ => 0,
        }
    }
}

// Read after normal OFF. Both regional 3C images return these same values.
const THREE_C_QUERIES: &[(Address, i32)] = &[((4, 1), 100), ((4, 3), 0), ((9, 4), 0)];

pub(super) fn for_selector(id: &str) -> &'static Expectations {
    match id {
        "mb3" => &MB3,
        "meb1" => &MEB1,
        "mb5" => &MB5,
        "vb4" => &VB4,
        "za1" => &ZA1,
        "mb4" => &MB4,
        "mb4a" => &MB4A,
        "rmb1" => &RMB1,
        _ => panic!("missing UART expectations for {id}"),
    }
}

static MB3: Expectations = Expectations {
    power: (2, 2),
    pm: (3, 6),
    ble_product: "1182",
    ble_order: BleOrder::BeforeVersion,
    preamble: Preamble::None,
    metadata: Metadata::None,
    clock_request: ClockRequest::PosixWhenCloud,
    original_auto_ota: false,
    notifications: Notifications {
        offline: true,
        door_event: "2",
        contact_order: ContactOrder::DoorBeforeOff,
        extra: ExtraNotifications::None,
    },
    original_door_ack_suffix: None,
    queries: &[
        ((4, 3), 100),
        ((4, 5), 0),
        ((9, 1), 3500),
        ((9, 2), 0),
        ((10, 1), 2150),
        ((10, 2), 1900),
        ((10, 3), 1600),
        ((10, 4), 1300),
        ((10, 5), 770),
        ((10, 6), 390),
        ((10, 7), 2150),
        ((10, 10), 14),
        ((15, 12), 0),
    ],
    idle_polls: Cadence::fixed(180),
    running_polls: Cadence::fixed(180),
    offline_reports: MB3_OFFLINE,
    cloud_reports: MB3_CLOUD,
    motor_sweep: None,
    original_auto_hz: 97,
    candidate_auto_hz: 399,
    original_stop_ms: NetworkTiming::new(1300, 1263),
    original_opening: OriginalOpening::Stops,
};

static MEB1: Expectations = Expectations {
    power: (2, 1),
    pm: (3, 4),
    ble_product: "7979",
    ble_order: BleOrder::AfterVersion,
    preamble: Preamble::EchoOff,
    metadata: Metadata::MacAndCountry,
    clock_request: ClockRequest::None,
    original_auto_ota: false,
    notifications: Notifications {
        offline: false,
        door_event: "4",
        contact_order: ContactOrder::OffBeforeDoor,
        extra: ExtraNotifications::None,
    },
    // The simulator peer misses the final space on this OEM event.
    original_door_ack_suffix: Some(" 9 4 "),
    queries: &[((9, 10), 0), ((9, 11), 0), ((14, 1), 14)],
    idle_polls: Cadence::fixed(200),
    // The sampled link alternates 200 and 220 ms on the running Elite.
    running_polls: Cadence::sampled(220, 200..=240),
    offline_reports: SILENT,
    cloud_reports: MEB1_CLOUD,
    motor_sweep: None,
    original_auto_hz: 313,
    candidate_auto_hz: 328,
    original_stop_ms: NetworkTiming::new(519, 508),
    original_opening: OriginalOpening::Stops,
};

static MB5: Expectations = Expectations {
    power: (2, 1),
    pm: (3, 4),
    ble_product: "5318",
    ble_order: BleOrder::AfterVersion,
    preamble: Preamble::None,
    metadata: Metadata::Mac,
    clock_request: ClockRequest::None,
    original_auto_ota: true,
    notifications: Notifications {
        offline: true,
        door_event: "3",
        contact_order: ContactOrder::DoorBeforeOff,
        extra: ExtraNotifications::None,
    },
    original_door_ack_suffix: None,
    queries: &[((9, 2), -1), ((9, 5), 12), ((9, 11), 0), ((14, 1), -1)],
    idle_polls: Cadence::fixed(140),
    running_polls: Cadence::fixed(140),
    offline_reports: MB5_OFFLINE,
    cloud_reports: MB5_CLOUD,
    motor_sweep: None,
    original_auto_hz: 312,
    candidate_auto_hz: 378,
    original_stop_ms: NetworkTiming::new(1084, 1060),
    original_opening: OriginalOpening::Stops,
};

static VB4: Expectations = Expectations {
    power: (2, 1),
    pm: (3, 4),
    ble_product: "4589",
    ble_order: BleOrder::AfterVersion,
    preamble: Preamble::None,
    metadata: Metadata::Mac,
    clock_request: ClockRequest::None,
    original_auto_ota: true,
    notifications: Notifications {
        offline: true,
        door_event: "3",
        contact_order: ContactOrder::DoorBeforeOff,
        extra: ExtraNotifications::None,
    },
    original_door_ack_suffix: None,
    queries: &[((9, 2), -1), ((9, 5), 12), ((9, 11), -1), ((14, 1), -1)],
    idle_polls: Cadence::fixed(140),
    running_polls: Cadence::fixed(140),
    offline_reports: VB4_OFFLINE,
    cloud_reports: VB4_CLOUD,
    motor_sweep: None,
    original_auto_hz: 262,
    candidate_auto_hz: 321,
    original_stop_ms: NetworkTiming::new(955, 891),
    original_opening: OriginalOpening::IdleClock {
        version: "0027",
        hz: 2,
        transition_ms: NetworkTiming::new(958, 894),
    },
};

static ZA1: Expectations = Expectations {
    power: (2, 1),
    pm: (3, 6),
    ble_product: "1167",
    ble_order: BleOrder::AfterVersion,
    preamble: Preamble::None,
    metadata: Metadata::Country,
    clock_request: ClockRequest::None,
    original_auto_ota: false,
    notifications: Notifications {
        offline: false,
        door_event: "2",
        contact_order: ContactOrder::DoorBeforeOff,
        extra: ExtraNotifications::Favorite,
    },
    original_door_ack_suffix: None,
    queries: &[
        ((10, 10), 14),
        ((13, 5), 1),
        ((13, 7), 1),
        ((15, 8), 0),
        ((15, 9), 0),
    ],
    idle_polls: Cadence::fixed(400),
    running_polls: Cadence::fixed(400),
    offline_reports: SILENT,
    cloud_reports: ZA1_CLOUD,
    motor_sweep: None,
    original_auto_hz: 425,
    candidate_auto_hz: 402,
    original_stop_ms: NetworkTiming::new(87, 97),
    original_opening: OriginalOpening::IdleClock {
        version: "0021",
        hz: 2,
        transition_ms: NetworkTiming::new(89, 98),
    },
};

/// Additional panel observations after the common Auto and contact trace.
/// Only the pinned offline sweep determines tachometer and stall phases.
pub(super) struct MotorSweep {
    pub(super) original_first_hz: u32,
    pub(super) sleep_hz: u32,
    pub(super) favorite_property: u32,
    pub(super) favorite_default: u32,
    pub(super) levels: &'static [(u32, u32)],
    pub(super) original_rpm: u32,
    /// Pinned 9:1 readings ten seconds into each step of the post-stall sweep.
    pub(super) original_rpm_at_10s: &'static [u32],
    pub(super) original_stall_stop_ms: u32,
    pub(super) original_three_hz_ms: u32,
    pub(super) combined_key: bool,
}

// Measured clocks in the pinned transfers. The radio sends RPM on one
// family and an index on the other. Include fractional periods and limits.
const DIRECT: &[(u32, u32)] = &[
    (300, 75),
    (388, 97),
    (400, 100),
    (850, 212),
    (1222, 305),
    (1279, 319),
    (1600, 400),
    (2000, 500),
    (2200, 550),
];
const INDEXED: &[(u32, u32)] = &[
    (0, 105),
    (1, 130),
    (2, 155),
    (3, 180),
    (4, 205),
    (5, 230),
    (6, 254),
    (7, 279),
    (8, 305),
    (9, 329),
    (10, 355),
    (11, 379),
    (12, 405),
    (13, 448),
    (14, 474),
];

const DIRECT_MOTOR: MotorSweep = MotorSweep {
    original_first_hz: 97,
    sleep_hz: 97,
    favorite_property: 3,
    favorite_default: 2000,
    levels: DIRECT,
    original_rpm: 2192,
    original_rpm_at_10s: &[340, 388, 400, 848, 1220, 1276, 1600, 2000, 2200],
    original_stall_stop_ms: 6336,
    original_three_hz_ms: 0,
    combined_key: true,
};

static MB4: Expectations = Expectations {
    power: (2, 1),
    pm: (3, 4),
    ble_product: "2819",
    ble_order: BleOrder::AfterVersion,
    preamble: Preamble::None,
    metadata: Metadata::Mac,
    clock_request: ClockRequest::Bare,
    original_auto_ota: false,
    notifications: Notifications {
        offline: true,
        door_event: "3",
        contact_order: ContactOrder::OffBeforeDoor,
        extra: ExtraNotifications::None,
    },
    original_door_ack_suffix: None,
    queries: THREE_C_QUERIES,
    idle_polls: Cadence::fixed(160),
    running_polls: Cadence::fixed(160),
    offline_reports: MB4_OFFLINE,
    cloud_reports: MB4_CLOUD,
    motor_sweep: Some(DIRECT_MOTOR),
    original_auto_hz: 212,
    candidate_auto_hz: 373,
    original_stop_ms: NetworkTiming::new(1027, 1048),
    original_opening: OriginalOpening::Stops,
};

static MB4A: Expectations = Expectations {
    power: (2, 1),
    pm: (3, 4),
    ble_product: "4692",
    ble_order: BleOrder::AfterVersion,
    preamble: Preamble::None,
    metadata: Metadata::MacAndCountry,
    clock_request: ClockRequest::Bare,
    original_auto_ota: false,
    notifications: Notifications {
        offline: true,
        door_event: "3",
        contact_order: ContactOrder::OffBeforeDoor,
        extra: ExtraNotifications::None,
    },
    original_door_ack_suffix: None,
    queries: THREE_C_QUERIES,
    idle_polls: Cadence::fixed(200),
    running_polls: Cadence::fixed(200),
    offline_reports: MB4A_OFFLINE,
    cloud_reports: MB4A_CLOUD,
    motor_sweep: Some(MotorSweep {
        original_rpm: 2196,
        original_rpm_at_10s: &[344, 388, 400, 848, 1220, 1272, 1600, 1996, 2200],
        original_stall_stop_ms: 6567,
        combined_key: false,
        ..DIRECT_MOTOR
    }),
    original_auto_hz: 212,
    candidate_auto_hz: 373,
    original_stop_ms: NetworkTiming::new(322, 386),
    original_opening: OriginalOpening::Stops,
};

static RMB1: Expectations = Expectations {
    power: (2, 1),
    pm: (3, 4),
    ble_product: "5251",
    ble_order: BleOrder::AfterVersion,
    preamble: Preamble::EarlyPoll,
    metadata: Metadata::Country,
    clock_request: ClockRequest::None,
    original_auto_ota: true,
    notifications: Notifications {
        offline: false,
        door_event: "3",
        contact_order: ContactOrder::DoorBeforeOff,
        extra: ExtraNotifications::Climate,
    },
    original_door_ack_suffix: None,
    queries: &[
        ((4, 1), 0),
        ((4, 3), 1000),
        ((4, 4), 0),
        ((9, 10), 2),
        ((11, 4), 0),
    ],
    // Both medians remain 220 ms despite slower intervals when the fan runs.
    idle_polls: Cadence::sampled(220, 200..=220),
    running_polls: Cadence::sampled(220, 200..=280),
    offline_reports: SILENT,
    cloud_reports: RMB1_CLOUD,
    motor_sweep: Some(MotorSweep {
        original_first_hz: 279,
        sleep_hz: 105,
        favorite_property: 11,
        favorite_default: 14,
        levels: INDEXED,
        original_rpm: 1932,
        original_rpm_at_10s: &[
            456, 524, 628, 728, 852, 932, 1080, 1160, 1268, 1368, 1444, 1596, 1640, 1832, 1996,
        ],
        original_stall_stop_ms: 13265,
        original_three_hz_ms: 345,
        combined_key: false,
    }),
    original_auto_hz: 279,
    candidate_auto_hz: 358,
    original_stop_ms: NetworkTiming::new(345, 347),
    // This original briefly passes through 3 Hz and still ends at zero.
    original_opening: OriginalOpening::BriefThreeHz {
        version: "0058",
        duration_ms: NetworkTiming::new(344, 345),
        cloud_previous_hz_ms: 1,
    },
};
