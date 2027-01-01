//! Select the EXTI vectors required by the board's GPIO inputs.
#[cfg(not(test))]
use purifier_profiles::boards::HostRouting;

const GROUPS: [(u16, &str); 7] = [
    (1 << 0, "0"),
    (1 << 1, "1"),
    (1 << 2, "2"),
    (1 << 3, "3"),
    (1 << 4, "4"),
    (0x03e0, "9_5"),
    (0xfc00, "15_10"),
];

// The PAC exposes EXTI0..15 as named, single-owner fields. The pin
// number supplies both the field token and the pending bit. No pin list
// is repeated in a board, and the HAL checks ExtiPin::ExtiChannel.
#[derive(Debug)]
struct Edges {
    channels: String,
    mask: u16,
}

#[cfg(not(test))]
pub fn emit(routes: &HostRouting) {
    println!(
        "cargo:rustc-check-cfg=cfg(contact_exti, values(\"0\", \"1\", \"2\", \"3\", \"4\", \"9_5\", \"15_10\"))"
    );
    let edges = resolve(|role| routes.pin(role)).unwrap_or_else(|reason| panic!("{reason}"));
    for (mask, group) in GROUPS {
        if edges.mask & mask != 0 {
            println!("cargo:rustc-cfg=contact_exti={group:?}");
        }
    }

    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build directory"));
    let binding = format!(
        "macro_rules! pinout {{ ($($board:tt)*) => {{ super::pinout::bind_board! {{ {}; $($board)* }} }}; }}",
        edges.channels
    );
    std::fs::write(out.join("exti.rs"), binding).expect("write interrupt channel bindings");
}

fn resolve(pad: impl Fn(&str) -> Option<&'static str>) -> Result<Edges, String> {
    let mut occupied = [None; 16];
    let mut lines = 0;
    let mut channels = Vec::new();
    for role in ["tach", "contact", "key", "lid"] {
        let pin = match pad(role) {
            Some(pin) => pin,
            None if role == "lid" => continue,
            None => return Err(format!("missing GPIO pad for EXTI role {role}")),
        };
        let number = match pin.as_bytes() {
            [b'P', b'A'..=b'K', b'0'..=b'9', ..] => pin[2..]
                .parse::<usize>()
                .ok()
                .filter(|&value| value < occupied.len()),
            _ => None,
        };
        let Some(number) = number else {
            return Err(format!("invalid EXTI pad {pin} for {role}"));
        };
        if let Some(other) = occupied[number].replace(role) {
            return Err(format!(
                "EXTI{number} is shared by {other} and {role} ({pin})"
            ));
        }
        let bit = 1 << number;
        lines |= bit;
        channels.push(format!("{role}: EXTI{number} = {bit}"));
    }
    Ok(Edges {
        channels: channels.join(", "),
        mask: lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn individual_and_shared_vectors_follow_the_pins() {
        let pads = |role: &str| match role {
            "tach" => Some("PA0"),
            "contact" => Some("PC4"),
            "key" => Some("PB7"),
            "lid" => Some("PA5"),
            _ => None,
        };
        let edges = resolve(pads).unwrap();
        assert_eq!(
            edges.channels,
            "tach: EXTI0 = 1, contact: EXTI4 = 16, key: EXTI7 = 128, lid: EXTI5 = 32"
        );
        let groups: Vec<_> = GROUPS
            .into_iter()
            .filter_map(|(mask, group)| (edges.mask & mask != 0).then_some(group))
            .collect();
        assert_eq!(groups, ["0", "4", "9_5"]);
    }

    #[test]
    fn different_ports_cannot_share_the_same_exti_line() {
        let error = resolve(|role| match role {
            "tach" => Some("PA4"),
            "contact" => Some("PB4"),
            _ => Some("PC7"),
        });
        assert_eq!(
            error.unwrap_err(),
            "EXTI4 is shared by tach and contact (PB4)"
        );
    }

    #[test]
    fn validates_required_pads_and_accepts_an_absent_lid() {
        assert!(resolve(|_| None).unwrap_err().contains("missing"));
        assert!(resolve(|_| Some("PA16")).unwrap_err().contains("invalid"));
        assert!(
            resolve(|role| match role {
                "tach" => Some("PA0"),
                "contact" => Some("PB4"),
                "key" => Some("PC10"),
                _ => None,
            })
            .is_ok()
        );
    }
}
