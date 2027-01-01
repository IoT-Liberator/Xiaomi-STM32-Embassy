//! Independent boundary values from the three reference controller runs.
use miot_session::{
    Frame, Link, Properties,
    Value::{Bool, Int, Text},
};
use purifier::{Appliance, Numeric, Polling};
use purifier_boards::{
    BoardProfile,
    fixtures::{MB4, MB4A, RMB1},
};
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
#[path = "segmented/panel.rs"]
mod panel;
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

#[test]
fn replacing_the_motor_keeps_the_panel_brightness_domain() {
    static BOARD: BoardProfile = BoardProfile {
        speeds: RMB1.speeds,
        ..MB4
    };
    let mut unit = Appliance::with_segments(&BOARD);
    assert_eq!(unit.settings().brightness, 8);
    assert!(unit.write_numeric(7, 2, Int(8)).is_ok());
    assert!(unit.write_numeric(7, 2, Int(9)).is_err());
}
