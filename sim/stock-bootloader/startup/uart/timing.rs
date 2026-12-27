//! Packet boundaries, field order and virtual milliseconds from each stimulus.
//! Grouping follows the pinned OEM images with a fixed radio response, clean
//! store and simulated PM of 74. Relative timing windows include the observed
//! scheduler phase when the first ON is delivered at 8 s, 9.2 s or 14 s.
//! Boot-timed reports can fall on either side of the first power command.
//! Where packets share a burst, `follows` also bounds their separation using
//! the observed OEM spacing. Independently triggered packets retain their
//! own deadlines even when the experiment puts them in the same phase.
//! Register a profile once below. reports.rs and polls.rs apply these
//! independent observations to both the OEM and candidate transcripts.
use super::polls::Cadence;
use super::reports::{boot_report, report, Plan};

pub(super) struct Timing {
    idle: Cadence,
    running: Cadence,
    offline: Plan,
    cloud: Plan,
}

impl Timing {
    fn fixed(ms: u64, offline: Plan, cloud: Plan) -> Self {
        Self {
            idle: Cadence::fixed(ms),
            running: Cadence::fixed(ms),
            offline,
            cloud,
        }
    }

    pub(super) fn polls(self, running: bool) -> Cadence {
        if running {
            self.running
        } else {
            self.idle
        }
    }

    pub(super) fn reports(self, cloud: bool) -> Plan {
        if cloud {
            self.cloud
        } else {
            self.offline
        }
    }
}

pub(super) fn for_profile(id: &str) -> Timing {
    match id {
        "mb3" => Timing::fixed(180, MB3_OFFLINE, MB3_CLOUD),
        "mb4" => Timing::fixed(160, MB4_OFFLINE, MB4_CLOUD),
        "mb4a" => Timing::fixed(200, MB4A_OFFLINE, MB4A_CLOUD),
        "mb5" => Timing::fixed(140, MB5_OFFLINE, MB5_CLOUD),
        "vb4" => Timing::fixed(140, VB4_OFFLINE, VB4_CLOUD),
        "za1" => Timing::fixed(400, SILENT, ZA1_CLOUD),
        // The OEM Elite alternates 200 and 220 ms on the sampled link
        // when running. The maximum is 240 ms in this scenario.
        "meb1" => Timing {
            idle: Cadence::fixed(200),
            running: Cadence {
                interval_ms: 220,
                observed_ms: 200..=240,
            },
            offline: SILENT,
            cloud: MEB1_CLOUD,
        },
        // The pinned 4 Lite has 200/220 ms idle spacing. While running,
        // its slower intervals reach 280 ms. Both medians remain 220 ms.
        "rmb1" => Timing {
            idle: Cadence {
                interval_ms: 220,
                observed_ms: 200..=220,
            },
            running: Cadence {
                interval_ms: 220,
                observed_ms: 200..=280,
            },
            offline: SILENT,
            cloud: RMB1_CLOUD,
        },
        _ => unreachable!("missing factory UART timing"),
    }
}

const SILENT: Plan = Plan {
    startup: &[],
    power_on: &[],
    contact_open: &[],
    restart: &[],
    power_off: &[],
};

const MB3_OFFLINE: Plan = Plan {
    startup: &[
        report(3440, 3440, &[(3, 6)]),
        report(3540, 3540, &[(14, 1)]).follows(100, 100),
        report(3660, 3660, &[(2, 2)]).follows(120, 120),
        report(3760, 3760, &[(2, 5)]).follows(100, 100),
    ],
    power_on: &[
        report(1740, 1900, &[(2, 2)]),
        report(1860, 2020, &[(2, 4)]).follows(120, 120),
        report(11820, 11940, &[(3, 6)]),
    ],
    contact_open: &[
        report(940, 1060, &[(2, 2)]),
        report(1040, 1160, &[(2, 5)]).follows(100, 100),
    ],
    restart: &[
        report(1720, 1920, &[(2, 2)]),
        report(1840, 2040, &[(2, 4)]).follows(120, 120),
    ],
    power_off: &[
        report(100, 220, &[(2, 2)]),
        report(200, 320, &[(2, 5)]).follows(100, 100),
    ],
};

const MB3_CLOUD: Plan = Plan {
    power_on: &[
        boot_report(8640, 8660, &[(13, 1)]),
        report(1740, 1900, &[(2, 2)]),
        report(1860, 2020, &[(2, 4)]).follows(120, 120),
        report(11820, 11940, &[(3, 6)]),
    ],
    ..MB3_OFFLINE
};

const MEB1_CLOUD: Plan = Plan {
    power_on: &[
        report(220, 240, &[(2, 1)]),
        report(6220, 6320, &[(3, 4)]),
        report(6320, 6420, &[(3, 9)]).follows(100, 100),
    ],
    contact_open: &[report(960, 980, &[(2, 1)])],
    restart: &[report(200, 220, &[(2, 1)])],
    power_off: &[report(220, 240, &[(2, 1)])],
    ..SILENT
};

const MB5_OFFLINE: Plan = Plan {
    startup: &[
        report(1700, 1700, &[(2, 2)]),
        report(1720, 1720, &[(12, 1)]).follows(20, 20),
        report(1840, 1840, &[(2, 1)]).follows(120, 120),
        report(6320, 6320, &[(11, 1)]),
    ],
    power_on: &[
        report(20, 200, &[(2, 1)]),
        report(300, 440, &[(4, 4)]),
        report(320, 460, &[(4, 1)]).follows(20, 20),
        report(320, 480, &[(2, 5)]).follows(0, 20),
        report(2540, 4500, &[(3, 4)]),
        report(2680, 4640, &[(2, 5)]).follows(120, 140),
        report(14460, 14480, &[(2, 5)]).follows(9960, 9980),
    ],
    contact_open: &[report(880, 880, &[(2, 1)])],
    restart: &[
        report(160, 180, &[(2, 1)]),
        report(340, 440, &[(4, 4)]),
        report(360, 460, &[(4, 1)]).follows(20, 20),
        report(360, 460, &[(2, 5)]).follows(0, 20),
    ],
    power_off: &[report(40, 160, &[(2, 1)])],
};

const MB5_CLOUD: Plan = Plan {
    startup: &[
        report(1700, 1700, &[(2, 2)]),
        report(1720, 1720, &[(12, 1)]).follows(20, 20),
        report(1840, 1840, &[(2, 1)]).follows(120, 120),
        report(6320, 6320, &[(11, 1)]),
        report(
            7320,
            7320,
            &[
                (2, 1),
                (2, 5),
                (2, 4),
                (3, 4),
                (3, 1),
                (3, 7),
                (4, 1),
                (4, 3),
                (4, 4),
                (6, 1),
                (8, 1),
                (2, 6),
                (13, 2),
                (9, 5),
                (9, 9),
                (12, 1),
                (1, 5),
            ],
        ),
    ],
    ..MB5_OFFLINE
};

const VB4_OFFLINE: Plan = Plan {
    startup: &[
        report(1420, 1420, &[(12, 1)]),
        report(1540, 1540, &[(12, 3)]).follows(120, 120),
        report(1640, 1640, &[(9, 12)]).follows(100, 100),
        report(1760, 1760, &[(2, 2)]).follows(120, 120),
        report(3520, 3520, &[(2, 1)]),
        report(4560, 4560, &[(3, 8)]),
        report(4680, 4680, &[(3, 4)]).follows(120, 120),
        report(4780, 4780, &[(3, 9)]).follows(100, 100),
        report(6380, 6380, &[(11, 1)]),
    ],
    power_on: &[
        report(100, 240, &[(2, 1)]),
        report(220, 540, &[(12, 3)]),
        report(340, 660, &[(9, 12)]).follows(100, 120),
        report(440, 760, &[(4, 4)]).follows(100, 120),
        report(540, 860, &[(4, 1)]).follows(100, 120),
        report(640, 980, &[(2, 2)]).follows(100, 120),
        report(760, 1080, &[(2, 5)]).follows(100, 120),
        report(860, 1180, &[(2, 5)]).follows(100, 120),
        report(4380, 4560, &[(3, 8)]),
    ],
    contact_open: &[report(760, 900, &[(2, 1)])],
    restart: &[
        report(120, 240, &[(2, 1)]),
        report(220, 360, &[(12, 3)]).follows(100, 220),
        report(340, 460, &[(9, 12)]).follows(100, 120),
        report(440, 580, &[(4, 4)]).follows(100, 120),
        report(540, 680, &[(4, 1)]).follows(100, 120),
        report(660, 780, &[(2, 2)]).follows(100, 120),
        report(760, 880, &[(2, 5)]).follows(100, 120),
    ],
    power_off: &[report(100, 100, &[(2, 1)])],
};

const VB4_CLOUD: Plan = Plan {
    startup: &[
        report(1420, 1420, &[(12, 1)]),
        report(1540, 1540, &[(12, 3)]).follows(120, 120),
        report(1640, 1640, &[(9, 12)]).follows(100, 100),
        report(1760, 1760, &[(2, 2)]).follows(120, 120),
        report(3520, 3520, &[(2, 1)]),
        report(4560, 4560, &[(3, 8)]),
        report(4680, 4680, &[(3, 4)]).follows(120, 120),
        report(4780, 4780, &[(3, 9)]).follows(100, 100),
        report(6380, 6380, &[(11, 1)]),
        report(
            6520,
            6520,
            &[
                (2, 1),
                (2, 5),
                (2, 4),
                (3, 4),
                (3, 8),
                (3, 1),
                (3, 7),
                (3, 9),
                (4, 1),
                (4, 3),
                (4, 4),
                (6, 1),
                (8, 1),
                (2, 6),
                (13, 2),
                (9, 5),
                (15, 1),
                (9, 9),
                (1, 5),
            ],
        ),
    ],
    power_on: &[
        report(100, 240, &[(2, 1)]),
        boot_report(8300, 8340, &[(12, 1)]),
        boot_report(8400, 8440, &[(12, 3)]).follows(100, 100),
        boot_report(8520, 8560, &[(9, 12)]).follows(120, 120),
        report(220, 540, &[(12, 3)]).follows(100, 100),
        report(340, 660, &[(9, 12)]).follows(100, 120),
        report(440, 760, &[(4, 4)]).follows(100, 120),
        report(540, 860, &[(4, 1)]).follows(100, 120),
        report(640, 980, &[(2, 2)]).follows(100, 120),
        report(760, 1080, &[(2, 5)]).follows(100, 120),
        report(860, 1180, &[(2, 5)]).follows(100, 120),
        report(4380, 4560, &[(3, 8)]),
    ],
    ..VB4_OFFLINE
};

const ZA1_CLOUD: Plan = Plan {
    startup: &[
        report(2040, 2040, &[(3, 6)]),
        report(
            2420,
            2420,
            &[
                (2, 1),
                (2, 5),
                (10, 10),
                (3, 1),
                (3, 6),
                (3, 7),
                (3, 8),
                (4, 3),
                (4, 5),
                (7, 1),
                (6, 1),
            ],
        ),
    ],
    power_on: &[
        report(0, 40, &[(2, 1)]),
        boot_report(12040, 12040, &[(3, 8)]),
        boot_report(12040, 12040, &[(3, 7)]).follows(0, 0),
        report(9660, 9660, &[(4, 3)]),
    ],
    contact_open: &[report(80, 120, &[(2, 1)])],
    restart: &[report(20, 40, &[(2, 1)])],
    power_off: &[report(20, 40, &[(2, 1)])],
};

const MB4_OFFLINE: Plan = Plan {
    power_on: &[
        report(100, 100, &[(2, 1), (2, 4)]),
        report(14060, 14180, &[(3, 4)]),
    ],
    contact_open: &[report(1060, 1060, &[(2, 1)])],
    restart: &[report(100, 100, &[(2, 1), (2, 4)])],
    power_off: &[report(100, 100, &[(2, 1)])],
    ..SILENT
};

const MB4_CLOUD: Plan = Plan {
    power_on: &[
        report(100, 100, &[(2, 1), (2, 4)]),
        boot_report(
            8500,
            8620,
            &[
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
            ],
        ),
        boot_report(
            11600,
            11600,
            &[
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
            ],
        ),
        report(14060, 14180, &[(3, 4)]),
    ],
    ..MB4_OFFLINE
};

const MB4A_OFFLINE: Plan = Plan {
    power_on: &[
        report(140, 200, &[(2, 1), (2, 4)]),
        report(4100, 4880, &[(3, 4)]),
    ],
    contact_open: &[report(340, 560, &[(2, 1)])],
    restart: &[report(140, 140, &[(2, 1), (2, 4)])],
    power_off: &[report(140, 140, &[(2, 1)])],
    ..SILENT
};

const MB4A_CLOUD: Plan = Plan {
    power_on: &[
        report(140, 200, &[(2, 1), (2, 4)]),
        boot_report(
            8660,
            8760,
            &[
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
            ],
        ),
        boot_report(
            11600,
            11620,
            &[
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
            ],
        ),
        report(4100, 4880, &[(3, 4)]),
    ],
    ..MB4A_OFFLINE
};

const RMB1_CLOUD: Plan = Plan {
    startup: &[report(
        5180,
        5180,
        &[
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
        ],
    )],
    power_on: &[
        report(500, 520, &[(2, 1), (2, 2)]),
        report(560, 1080, &[(4, 1), (4, 3), (4, 4)]),
    ],
    contact_open: &[report(60, 60, &[(2, 1)])],
    restart: &[
        report(500, 500, &[(2, 1), (2, 2)]),
        report(780, 960, &[(4, 1), (4, 3), (4, 4)]),
        report(1020, 1200, &[(4, 1), (4, 3), (4, 4)]).follows(240, 240),
    ],
    power_off: &[report(40, 40, &[(2, 1)])],
};
