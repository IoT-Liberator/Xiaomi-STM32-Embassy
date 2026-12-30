//! The same MIIO queries enter both application adapters in src/miio/mod.rs.
//! Slot metadata selection is covered in mcu/crates/link-service/tests/service91.rs.
#[path = "support/numeric_radio.rs"]
mod numeric_radio;
#[path = "support/radio.rs"]
mod radio;

use purifier_boards::{MB4, MB4A, RMB1};

#[test]
fn installed_version_is_readable_before_and_after_the_service_91_probe() {
    // Use independent input strings and expected bytes, including the CR.
    let build = option_env!("FIRMWARE_BUILD")
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .unwrap_or(0);
    let version = format!("91 5 0 \"{}+{build:08x}\"", env!("CARGO_PKG_VERSION"));
    let get = "get_properties 91 5";
    let expected = format!("result {version}\r");

    for model in radio::OLED {
        let mut host = radio::Radio::new(model);
        assert_eq!(host.request(get), expected);
        assert_eq!(host.get(1), "0 1");
        assert_eq!(host.request(get), expected);
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = numeric_radio::Peer::new(board);
        host.ask(get, &version);
        host.ask("get_properties 91 1", "91 1 0 1");
        host.ask(get, &version);
    }
}
