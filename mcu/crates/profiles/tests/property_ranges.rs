//! Selected wire domains without a device, radio cache or property mutation.
use miio_device::profile::{Profile, Tag};
use miio_device::range::{Domain, Query};
use miio_device::{DeviceState, Service91, Values3h};
use purifier_profiles::wire::{MB3, MB5, MEB1, VB4, ZA1};

fn range(
    profile: &Profile,
    view: &DeviceState,
    (siid, piid): (u16, u16),
    op: u8,
) -> Result<Domain, i32> {
    profile.range(Query { siid, piid, op }, view)
}

fn domain(min: i32, max: i32, decimals: u8) -> Result<Domain, i32> {
    Ok(Domain {
        min,
        max,
        step: 1,
        decimals,
    })
}

#[test]
fn pm25_ranges_follow_the_current_format_and_host_view() {
    let mut view = DeviceState {
        pm25: Some(120),
        service91: Service91 {
            sensor_kind: Some(0x42),
            ..Service91::default()
        },
        pm25_h42_limit: Some(999),
        ..DeviceState::default()
    };
    assert_eq!(range(&MB3.wire, &view, (3, 6), 0), domain(0, 600, 0));
    view.pm25_wide = true;
    assert_eq!(range(&MB3.wire, &view, (3, 6), 0), domain(0, 999, 0));
    for (product, address, cap) in [
        (&MEB1, (3, 4), 1000),
        (&MB5, (3, 4), 1000),
        (&VB4, (3, 4), 1000),
        (&ZA1, (3, 6), 600),
    ] {
        assert_eq!(range(&product.wire, &view, address, 0), domain(0, cap, 0));
    }
    view.service91.sensor_kind = Some(0x43);
    assert_eq!(range(&MB3.wire, &view, (3, 6), 0), domain(0, 1000, 0));
    for (product, address, cap) in [
        (&MEB1, (3, 4), 1000),
        (&MB5, (3, 4), 1000),
        (&VB4, (3, 4), 1000),
        (&ZA1, (3, 6), 600),
    ] {
        assert_eq!(range(&product.wire, &view, address, 0), domain(0, cap, 0));
        assert_eq!(range(&product.wire, &view, address, 1), Err(-4003));
    }
    view.service91.sensor_kind = Some(0x44);
    for (product, address, min, max) in [
        (&MB3, (3, 6), 0, 600),
        (&MEB1, (3, 4), 1, 600),
        (&MB5, (3, 4), 0, 1000),
        (&VB4, (3, 4), 0, 1000),
        (&ZA1, (3, 6), 1, 600),
    ] {
        assert_eq!(range(&product.wire, &view, address, 0), domain(min, max, 0));
    }
    view.pm25 = None;
    assert_eq!(range(&MB3.wire, &view, (3, 6), 0), Err(-4004));
    assert_eq!(range(&MB3.wire, &view, (3, 6), 1), Err(-4003));
    view.pm25 = Some(0);
    assert_eq!(range(&MB3.wire, &view, (3, 6), 0), domain(0, 600, 0));
    view.service91.sensor_kind = None;
    assert_eq!(range(&MB3.wire, &view, (3, 6), 0), Err(-4004));
}

#[test]
fn climate_reports_scaled_temperature_and_never_advertises_writes() {
    let mut view = DeviceState {
        temp_deci: Some(-1),
        humidity: Some(0),
        ..DeviceState::default()
    };
    for (product, temp, rh, min, max) in [
        (&MB3, (3, 8), (3, 7), -400, 1250),
        (&MEB1, (3, 7), (3, 1), -300, 1000),
        (&MB5, (3, 7), (3, 1), -300, 1000),
        (&VB4, (3, 7), (3, 1), -300, 1000),
        (&ZA1, (3, 8), (3, 7), -300, 1000),
    ] {
        assert_eq!(range(&product.wire, &view, temp, 0), domain(min, max, 1));
        assert_eq!(range(&product.wire, &view, rh, 0), domain(0, 100, 0));
        assert_eq!(range(&product.wire, &view, temp, 1), Err(-4003));
        assert_eq!(range(&product.wire, &view, rh, 1), Err(-4003));
    }
    view.temp_deci = Some(1001);
    assert_eq!(range(&MEB1.wire, &view, (3, 7), 0), Err(-4004));
    assert_eq!(range(&MB3.wire, &view, (3, 8), 0), domain(-400, 1250, 1));
    view.humidity = None;
    assert_eq!(range(&MB3.wire, &view, (3, 7), 0), Err(-4004));
}

#[test]
fn control_domains_use_the_selected_controller_and_direction() {
    let view = DeviceState {
        motor_rpm: Some(1000),
        ..DeviceState::default()
    };
    assert_eq!(range(&MB3.wire, &view, (10, 8), 0), domain(0, 3000, 0));
    assert_eq!(range(&MB3.wire, &view, (10, 8), 1), domain(300, 2200, 0));
    assert_eq!(range(&MB3.wire, &view, (15, 10), 1), Err(-4003));
    assert_eq!(range(&MB3.wire, &view, (6, 1), 0), domain(0, 2, 0));
    assert_eq!(range(&MB3.wire, &view, (6, 1), 1), domain(0, 2, 0));
    assert_eq!(range(&MB3.wire, &view, (2, 2), 1), Err(-4003));
    assert_eq!(range(&ZA1.wire, &view, (2, 5), 1), domain(0, 2, 0));
    assert_eq!(range(&MEB1.wire, &view, (2, 4), 1), domain(0, 3, 0));
    assert_eq!(range(&MEB1.wire, &view, (14, 1), 1), domain(0, 14, 0));
    assert_eq!(range(&VB4.wire, &view, (9, 2), 1), domain(200, 2300, 0));
    assert_eq!(range(&VB4.wire, &view, (9, 1), 0), Err(-4003));
    assert_eq!(range(&VB4.wire, &view, (9, 5), 0), domain(0, 12, 0));
    assert_eq!(range(&VB4.wire, &view, (15, 1), 1), domain(0, 11, 0));
    assert_eq!(range(&VB4.wire, &view, (9, 9), 1), domain(1, 3, 0));
    assert_eq!(range(&VB4.wire, &view, (12, 3), 0), Err(-4003));
    assert_eq!(range(&VB4.wire, &view, (0, 5), 1), Err(-4005));
    assert_eq!(range(&VB4.wire, &view, (9, 5), 2), Err(-4005));
}

#[test]
fn eeprom_and_tag_writes_require_current_state() {
    let mut view = DeviceState::default();
    assert_eq!(range(&MB3.wire, &view, (9, 1), 1), Err(-4004));
    assert_eq!(range(&MB3.wire, &view, (10, 1), 1), Err(-4003));
    view.values_3h = Values3h {
        filter_write_max_h: Some(4271),
        country: Some(44),
        aqi_bands: Some([35, 75, 115, 150, 250]),
        ..Values3h::default()
    };
    assert_eq!(range(&MB3.wire, &view, (9, 1), 1), domain(2000, 6000, 0));
    assert_eq!(range(&MB3.wire, &view, (10, 2), 1), domain(300, 2200, 0));
    assert_eq!(range(&MB3.wire, &view, (13, 6), 1), domain(36, 114, 0));
    assert_eq!(range(&MB3.wire, &view, (13, 9), 1), domain(0, 65534, 0));
    assert_eq!(range(&MB3.wire, &view, (15, 12), 1), Err(-4004));
    assert_eq!(range(&MB3.wire, &view, (9, 2), 1), Err(-4004));
    view.values_3h.country = Some(1);
    view.values_3h.tag_writable = true;
    assert_eq!(range(&MB3.wire, &view, (9, 2), 1), domain(0, 4271, 0));
    assert_eq!(range(&MB3.wire, &view, (15, 12), 1), domain(0, 1, 0));
    view.values_3h.filter_write_max_h = Some(u32::MAX);
    assert_eq!(range(&MB3.wire, &view, (9, 2), 1), Err(-4003));
    assert_eq!(range(&VB4.wire, &view, (10, 1), 1), Err(-4004));
    view.model_state.tag = Some(Tag {
        uid: [1; 7],
        pages: None,
    });
    view.model_state.filter_days = Some(222);
    view.filter_hours = Some(72);
    assert_eq!(range(&VB4.wire, &view, (10, 1), 1), domain(0, 10000, 0));
    assert_eq!(range(&VB4.wire, &view, (10, 1), 0), domain(0, 65000, 0));
    assert_eq!(range(&MEB1.wire, &view, (10, 1), 0), Err(-4003));
    assert_eq!(range(&VB4.wire, &view, (4, 4), 0), domain(0, 291, 0));
    assert_eq!(range(&VB4.wire, &view, (4, 4), 1), Err(-4003));
}

#[test]
fn extension_ranges_keep_particle_words_and_identify_separate() {
    let mut view = DeviceState::default();
    assert_eq!(range(&VB4.wire, &view, (91, 10), 0), Err(-4004));
    assert_eq!(range(&VB4.wire, &view, (91, 15), 0), Err(-4004));
    view.service91 = Service91 {
        pm1: Some(0),
        pm10: Some(170),
        sensor_fan: Some(350),
        coarse: Some(18),
        sensor_kind: Some(0x44),
        ..Service91::default()
    };
    for piid in 10..=12 {
        assert_eq!(range(&VB4.wire, &view, (91, piid), 0), domain(0, 65535, 0));
        assert_eq!(range(&VB4.wire, &view, (91, piid), 1), Err(-4003));
    }
    assert_eq!(range(&VB4.wire, &view, (91, 14), 0), Err(-4003));
    assert_eq!(range(&VB4.wire, &view, (91, 15), 0), domain(1, 100, 0));
    assert_eq!(range(&VB4.wire, &view, (91, 21), 1), domain(0, 600, 0));
    assert_eq!(range(&VB4.wire, &view, (91, 21), 0), Err(-4003));
}
