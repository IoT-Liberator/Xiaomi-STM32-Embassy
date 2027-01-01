//! Independent boundary values from the three reference controller runs.
use miot_session::{
    Frame, Link, Properties,
    Value::{Bool, Int, Text},
};
use purifier::{Appliance, Numeric, Polling};
use purifier_boards::{BoardProfile, MB4, MB4A, RMB1};
use purifier_core::Mode;

fn running(board: &'static BoardProfile) -> Appliance<Numeric> {
    let mut unit = Appliance::with_segments(board);
    assert_eq!(unit.demand_rpm(0, &mut Polling::new(false), true), None);
    unit.write_numeric(2, 1, Bool(true)).unwrap();
    unit
}

fn receive(
    link: &mut Link,
    unit: &mut Appliance<Numeric>,
    now: u64,
    bytes: &[u8],
) -> Option<Frame> {
    bytes.iter().find_map(|&byte| link.receive(byte, now, unit))
}

#[path = "segmented/controls.rs"]
mod controls;
#[path = "segmented/properties.rs"]
mod properties;
#[path = "segmented/reports.rs"]
mod reports;

#[path = "segmented/curves.rs"]
mod curves;
#[path = "segmented/filter_usage.rs"]
mod filter_usage;
#[path = "segmented/restore.rs"]
mod restore;
