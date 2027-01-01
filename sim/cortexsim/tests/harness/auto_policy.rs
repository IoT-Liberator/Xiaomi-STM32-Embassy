//! Drive both UART adapters with the same companion packets. Expected
//! fractions are independent evaluations of the planar curve at 35 µg/m³.
const CARBON: &str = include_str!("../../../../docs/protocols/service-91/activated-carbon.tsv");

pub fn carbon(mut exchange: impl FnMut(&str) -> String) {
    for line in CARBON.lines() {
        let (command, expected) = line.split_once('\t').unwrap();
        assert_eq!(exchange(command), expected, "{command}");
    }
}

pub fn custom(rpm: [i32; 6], mut exchange: impl FnMut(&str) -> String) {
    let mask = exchange("down get_properties 91 2");
    let mask: u16 = mask
        .strip_prefix("result 91 2 0 ")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(mask & (2 | 1024 | 2048), 2 | 1024 | 2048);

    // Replacing Custom with an identical exponent and offset must still
    // change the PM response. Sleep keeps its own revision throughout.
    for (selector, rev, gamma, fraction) in [
        (2, 71, 60, 0.63047417048917_f64),
        (2, 72, 150, 0.31562271208560),
        (2, 73, 100, 0.46356662925129),
        (0, 74, 100, 0.0),
    ] {
        let write = format!(r#"down set_properties 91 31 "{selector},{rev},{gamma},0,5""#);
        assert_eq!(exchange(&write), "result 91 31 0", "{write}");
        let record = exchange("down get_properties 91 30");
        let fields: Vec<_> = record
            .strip_prefix("result 91 30 0 \"")
            .unwrap()
            .strip_suffix('"')
            .unwrap()
            .split(',')
            .collect();
        assert_eq!(fields.len(), 16);
        assert_eq!(fields[5], rev.to_string());
        assert_eq!(fields[6], gamma.to_string());
        assert_eq!(&fields[9..13], ["0", "100", "0", "0"]);
        let target = if selector == 0 {
            rpm[2]
        } else {
            rpm[0] + (f64::from(rpm[5] - rpm[0]) * fraction).round() as i32
        };
        assert_eq!(fields[14], target.to_string(), "{write}: {record}");
    }
}
