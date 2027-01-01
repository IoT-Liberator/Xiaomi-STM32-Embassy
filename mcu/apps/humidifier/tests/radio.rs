//! CA4 polling, property requests and telemetry as UART lines.

use humidifier::products::ca4::PRODUCT as CA4;
use humidifier::{Demand, Humidifier, Observations};
use smartmi_link::{Frame, Link};

fn receive_line(link: &mut Link, unit: &mut Humidifier, now_ms: u64, line: &[u8]) -> Option<Frame> {
    line.iter()
        .filter_map(|&byte| link.receive(byte, now_ms, unit))
        .next()
}

#[test]
fn radio_round_trip_sets_intent_and_reads_telemetry() {
    let mut link = Link::new(&CA4.protocol);
    let mut unit = Humidifier::new(&CA4);
    unit.observe(Observations {
        water_level: Some(0),
        temperature_tenths_celsius: Some(-5),
        ..Observations::default()
    });

    assert_eq!(
        link.poll(0).unwrap().as_bytes(),
        b"model zhimi.humidifier.ca4\r"
    );
    assert!(receive_line(&mut link, &mut unit, 1, b"ok\r").is_none());
    assert_eq!(link.poll(201).unwrap().as_bytes(), b"get_down\r");

    let write = receive_line(
        &mut link,
        &mut unit,
        202,
        b"down set_properties 2 6 55 2 1 true 2 7 12\r",
    )
    .unwrap();
    assert_eq!(write.as_bytes(), b"result 2 6 0 2 1 0 2 7 -4002\r");
    assert_eq!(unit.demand(), Demand::Automatic { target_percent: 55 });

    assert!(receive_line(&mut link, &mut unit, 203, b"ok\r").is_none());
    assert_eq!(link.poll(403).unwrap().as_bytes(), b"get_down\r");
    let read = receive_line(
        &mut link,
        &mut unit,
        404,
        b"down get_properties 2 7 3 7 3 9 2 1\r",
    )
    .unwrap();
    assert_eq!(
        read.as_bytes(),
        b"result 2 7 0 0 3 7 0 -0.5 3 9 -4004 2 1 0 true\r"
    );
}
