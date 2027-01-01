//! Synthetic producers shared by the pixel tests and the gallery.
#![allow(dead_code)]
use external_air::{Channel, LOCAL, Observation, Sources, Value};
use purifier_core::{
    Controller, CurveSet,
    curve::CurveParams,
    demand_ramp::{Active, Inputs},
};
use purifier_profiles::wire::Product;
use purifier_ui::{Status, panel::Presentation};

pub const IKEA: u16 = 51;
pub const PURIFIER: u16 = 23;
pub const T: u64 = 20_000;

pub fn observation(id: u16, seq: u16, values: [Option<i32>; 6]) -> Observation {
    Observation {
        id,
        seq,
        age_ms: 0,
        remaining_ms: 60_000,
        values: values.map(|v| v.map(Value::Valid)),
    }
}

pub fn sources() -> Sources {
    sources_at(T - 400)
}

pub fn sources_at(start: u64) -> Sources {
    let mut air = Sources::new();
    air.local(Channel::Pm25, Some(12), 0, 60_000);
    air.local(Channel::Temperature, Some(220), 0, 60_000);
    air.local(Channel::Humidity, Some(450), 0, 60_000);
    air.set_enabled(true);
    air.register(IKEA, "ALPSTUGA", 0x31).unwrap();
    air.register(PURIFIER, "4 Pro", 0x07).unwrap();
    let mut a = observation(IKEA, 1, [Some(34), None, None, None, Some(230), Some(480)]);
    a.age_ms = 8_000;
    air.observe(start, a).unwrap();
    let mut b = observation(PURIFIER, 1, [Some(20), Some(6), Some(80), None, None, None]);
    b.age_ms = 2_000;
    air.observe(start, b).unwrap();
    air
}

pub fn demand(air: &mut Sources, product: &'static Product, now: u64) {
    let ctl = Controller::for_profile(
        super::product::settings(),
        product.speeds,
        purifier_core::BRIGHTNESS_MAX,
    )
    .unwrap();
    let mut request = Inputs {
        now_ms: now,
        inhibit: false,
        off: false,
        update_hold: false,
        set: Some(CurveSet::Auto),
        params: CurveParams::AUTO_DEFAULT,
        active: Some(Active {
            response: purifier_core::curve::Response::Anchored,
            x: ctl.anchor_x(),
            y: ctl.curve_anchors(CurveSet::Auto).unwrap(),
        }),
        pm25_x10: air
            .reading(LOCAL, Channel::Pm25, now)
            .valid()
            .map(|pm| u16::try_from(pm).unwrap().saturating_mul(10)),
        fixed: 0,
        floor: 0,
    };
    air.apply(&mut request, &ctl);
}

pub fn snapshot(
    product: &'static Product,
    air: &mut Sources,
    presentation: &mut Presentation,
    now: u64,
    mut status: Status,
) -> Status {
    demand(air, product, now);
    presentation.project(now, air, &mut status);
    status
}
