//! Selected wire domains without a device, radio cache or property mutation.
use miio_device::profile::{Profile, Tag};
use miio_device::range::{Domain, Query};
use miio_device::{DeviceState, Service91, V17Values};
use purifier_profiles::Model;
const MB3: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb3.expect_buffered());
const MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
const MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
const VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
const ZA1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Za1.expect_buffered());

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
fn indexed_slot_days_domain_follows_the_product_rating() {
    use purifier_profiles::{
        Product,
        catalogue::{Protocol, mb3},
        numeric::{NumericProperties, PropertyLayout, RadioInfo, Session},
    };
    static RADIO: NumericProperties = NumericProperties {
        properties: PropertyLayout::Indexed,
        radio_id: "example.airpurifier.indexed",
        ble: (1, 2),
        poll_ms: 200,
        radio_info: RadioInfo::Country,
    };
    let mut view = DeviceState::default();
    view.model_state.filter_days = Some(0);
    for (model, days) in [(Model::Mb3, 145), (Model::Meb1, 341), (Model::Rmb1, 291)] {
        let product = Product {
            protocol: Protocol::Numeric(Session::Buffered(&RADIO)),
            filter_lifetime: model.product().filter_lifetime,
            ..mb3::PRODUCT
        };
        let wire = product.control(Model::Mb3.expect_buffered()).wire;
        assert_eq!(range(&wire, &view, (4, 4), 0), domain(0, days, 0));
    }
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
fn v17_writable_settings_do_not_depend_on_the_filter_lifetime() {
    let mut view = DeviceState::default();
    view.v17.aqi_bands = Some([35, 75, 115, 150, 250]);
    view.v17.country = Some(1);
    view.model_state.tag_writable = true;
    for (loaded, lifetime) in [(false, Some(3600)), (true, None), (true, Some(u32::MAX))] {
        view.v17.settings_loaded = loaded;
        view.v17.filter_max_h = lifetime;
        for (address, min, max) in [
            ((9, 1), 2000, 6000),
            ((10, 5), 300, 2200),
            ((13, 6), 36, 114),
            ((15, 11), i32::MIN, i32::MAX),
            ((15, 12), 0, 1),
        ] {
            let expected = if loaded {
                domain(min, max, 0)
            } else {
                Err(-4004)
            };
            assert_eq!(range(&MB3.wire, &view, address, 1), expected, "{address:?}");
        }
        assert_eq!(range(&MB3.wire, &view, (13, 6), 0), domain(36, 114, 0));
        assert_eq!(range(&MB3.wire, &view, (13, 9), 1), domain(0, 65534, 0));
        let error = if lifetime == Some(u32::MAX) {
            -4003
        } else {
            -4004
        };
        assert_eq!(range(&MB3.wire, &view, (9, 2), 1), Err(error));
    }
}

#[test]
fn eeprom_and_tag_writes_require_current_state() {
    let mut view = DeviceState::default();
    assert_eq!(range(&MB3.wire, &view, (9, 1), 1), Err(-4004));
    assert_eq!(range(&MB3.wire, &view, (10, 1), 1), Err(-4003));
    view.v17 = V17Values {
        settings_loaded: true,
        filter_max_h: Some(4271),
        country: Some(44),
        aqi_bands: Some([35, 75, 115, 150, 250]),
        ..V17Values::default()
    };
    assert_eq!(range(&MB3.wire, &view, (9, 1), 1), domain(2000, 6000, 0));
    assert_eq!(range(&MB3.wire, &view, (10, 2), 1), domain(300, 2200, 0));
    assert_eq!(range(&MB3.wire, &view, (13, 6), 1), domain(36, 114, 0));
    assert_eq!(range(&MB3.wire, &view, (13, 9), 1), domain(0, 65534, 0));
    assert_eq!(range(&MB3.wire, &view, (15, 12), 1), Err(-4004));
    assert_eq!(range(&MB3.wire, &view, (9, 2), 1), Err(-4004));
    view.v17.country = Some(1);
    view.model_state.tag_writable = true;
    assert_eq!(range(&MB3.wire, &view, (9, 2), 1), domain(0, 4271, 0));
    assert_eq!(range(&MB3.wire, &view, (15, 12), 1), domain(0, 1, 0));
    // A malformed wire view cannot supply an i32 domain. HostLink validates
    // the stored cell before constructing this view, including erased cells.
    view.v17.filter_max_h = Some(u32::MAX);
    assert_eq!(range(&MB3.wire, &view, (9, 2), 1), Err(-4003));
    assert_eq!(range(&VB4.wire, &view, (10, 1), 1), Err(-4004));
    view.model_state.tag = Some(Tag {
        uid: [1; 7],
        pages: None,
    });
    view.model_state.tag_writable = false;
    assert_eq!(range(&VB4.wire, &view, (10, 1), 1), Err(-4004));
    view.model_state.tag_writable = true;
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
        particles: miio_device::ParticleWords {
            pm1: Some(0),
            pm10: Some(170),
            sensor_fan: Some(350),
            coarse: Some(18),
        },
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

#[test]
fn v17_headless_only_withdraws_display_properties() {
    let headless = MB3.wire.with_display(false);
    let mut view = DeviceState::default();
    view.v17.settings_loaded = true;
    view.v17.country = Some(1);
    view.v17.app_extra = Some(9);
    view.v17.temp_unit = Some(0);
    for op in [0, 1] {
        assert_eq!(range(&MB3.wire, &view, (15, 12), op), domain(0, 1, 0));
        assert_eq!(range(&headless, &view, (15, 12), op), Err(-4003));
        assert_eq!(
            range(&headless, &view, (15, 1), op),
            range(&MB3.wire, &view, (15, 1), op)
        );
    }
    assert_eq!(
        range(&headless, &view, (15, 1), 1),
        domain(i32::MIN, i32::MAX, 0)
    );
}
