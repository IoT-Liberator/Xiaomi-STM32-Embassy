//! Factory radio packet boundaries. Entries in a burst are sent separately,
//! with one acknowledgment each. A cloud snapshot uses one shared ACK.
use crate::profile::{Address, ReportStyle};

pub(super) type Group = &'static [Address];

const GAS_SNAPSHOT: Group = &[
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
];
const FILTER_SNAPSHOT: Group = &[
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
];
const DETAIL_SNAPSHOT: Group = &[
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
];

/// Delay from the triggering edge (ms), then the properties of one frame.
/// The clocks for boot, network attachment and fan operation run independently.
pub(super) type Burst = &'static [(u16, Group)];

pub(super) fn boot(style: ReportStyle) -> Burst {
    match style {
        ReportStyle::PowerMode => &[
            (3420, &[(3, 6)]),
            (3520, &[(14, 1)]),
            (3640, &[(2, 2)]),
            (3740, &[(2, 5)]),
        ],
        ReportStyle::Filter => &[
            (1610, &[(2, 2)]),
            (1630, &[(12, 1)]),
            (1750, &[(2, 1)]),
            (6230, &[(11, 1)]),
        ],
        ReportStyle::FilterDetails => &[
            (1340, &[(12, 1)]),
            (1460, &[(12, 3)]),
            (1560, &[(9, 12)]),
            (1680, &[(2, 2)]),
            (3440, &[(2, 1)]),
            (4480, &[(3, 8)]),
            (4600, &[(3, 4)]),
            (4700, &[(3, 9)]),
            (6300, &[(11, 1)]),
        ],
        ReportStyle::Gas | ReportStyle::ParticleBand | ReportStyle::BoundChanges => &[],
    }
}

pub(super) fn online(style: ReportStyle) -> Burst {
    match style {
        ReportStyle::PowerMode => &[(8640, &[(13, 1)])],
        ReportStyle::Filter => &[(7230, FILTER_SNAPSHOT)],
        ReportStyle::FilterDetails => &[
            (6440, DETAIL_SNAPSHOT),
            (8220, &[(12, 1)]),
            (8320, &[(12, 3)]),
            (8440, &[(9, 12)]),
        ],
        ReportStyle::Gas => &[
            (1980, &[(3, 6)]),
            (2360, GAS_SNAPSHOT),
            (11980, &[(3, 8)]),
            (11990, &[(3, 7)]),
        ],
        ReportStyle::ParticleBand | ReportStyle::BoundChanges => &[],
    }
}

/// A returning cloud peer needs current settings, including local changes
/// made while notifications were disabled. Do not replay old sensor bursts.
pub(super) fn reconnect(style: ReportStyle) -> Burst {
    match style {
        ReportStyle::Gas => &[(0, GAS_SNAPSHOT)],
        ReportStyle::ParticleBand => &[(
            0,
            &[
                (2, 1),
                (2, 2),
                (2, 4),
                (2, 5),
                (2, 6),
                (2, 7),
                (6, 1),
                (8, 1),
                (13, 2),
                (14, 1),
                (15, 1),
            ],
        )],
        _ => &[],
    }
}

// Filter identity is refreshed on first start and after access to the filter.
// A normal soft restart of the fan only confirms power and speed band.
// A change back to OFF cancels any remaining start and warm-up notifications.
pub(super) fn power(style: ReportStyle, on: bool, refresh_filter: bool) -> Burst {
    match (style, on) {
        (ReportStyle::BoundChanges, _) => &[],
        (ReportStyle::PowerMode, false) => &[(220, &[(2, 2)]), (320, &[(2, 5)])],
        (ReportStyle::PowerMode, true) => {
            &[(1860, &[(2, 2)]), (1980, &[(2, 4)]), (11860, &[(3, 6)])]
        }
        (ReportStyle::Gas, true) => &[(20, &[(2, 1)]), (9640, &[(4, 3)])],
        (ReportStyle::Gas, false) => &[(20, &[(2, 1)])],
        (ReportStyle::ParticleBand, true) => {
            &[(200, &[(2, 1)]), (6240, &[(3, 4)]), (6340, &[(3, 9)])]
        }
        (ReportStyle::ParticleBand, false) => &[(200, &[(2, 1)])],
        (ReportStyle::Filter, true) if !refresh_filter => {
            &[(140, &[(2, 1)]), (160, &[(2, 5)]), (4360, &[(2, 5)])]
        }
        (ReportStyle::FilterDetails, true) if !refresh_filter => {
            &[(100, &[(2, 1)]), (200, &[(2, 5)])]
        }
        (ReportStyle::Filter, true) => &[
            (140, &[(2, 1)]),
            (340, &[(4, 4)]),
            (360, &[(4, 1)]),
            (380, &[(2, 5)]),
        ],
        (ReportStyle::FilterDetails, true) => &[
            (100, &[(2, 1)]),
            (300, &[(12, 3)]),
            (420, &[(9, 12)]),
            (520, &[(4, 4)]),
            (620, &[(4, 1)]),
            (740, &[(2, 2)]),
            (840, &[(2, 5)]),
        ],
        (ReportStyle::Filter, false) => &[(100, &[(2, 1)])],
        (ReportStyle::FilterDetails, false) => &[(80, &[(2, 1)])],
    }
}

/// The first activation refreshes the speed band as the particle sensor
/// settles. A warm restart already has a usable sample.
pub(super) fn warmup(style: ReportStyle) -> Burst {
    match style {
        ReportStyle::Filter => &[(4400, &[(3, 4)]), (4520, &[(2, 5)]), (14480, &[(2, 5)])],
        ReportStyle::FilterDetails => &[(940, &[(2, 5)]), (4420, &[(3, 8)])],
        _ => &[],
    }
}
