//! Wire expectations independent of the application and its two domain adapters.
pub fn check(header: u8, mut request: impl FnMut(&str) -> String) {
    for piid in [10, 11, 12, 15] {
        let expected = match (piid, header) {
            (10 | 11, 0x42 | 0x44) | (12, 0x42) => {
                format!(r#"result 91 62 0 "1,91,{piid},0,0,65535,1,0""#)
            }
            (15, 0x44) => r#"result 91 62 0 "1,91,15,0,1,100,1,0""#.into(),
            _ => "result 91 62 -4004".into(),
        };
        let command = format!("range_get 91 62 91 {piid} 0");
        assert_eq!(
            request(&command),
            expected,
            "header {header:02x}, {command}"
        );
    }
}
