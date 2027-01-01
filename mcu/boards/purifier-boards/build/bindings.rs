//! Generate HAL bindings from the resolved plan. EXTI lines select their
//! grouped handlers. DMA, timer triggers and priorities are already allocated
//! in products/purifier/resources.rs.
use processors::resources::ExtiRoute;
#[cfg(not(test))]
use purifier_profiles::resources::Buffered;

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
pub fn emit(plan: &Buffered) {
    println!(
        "cargo:rustc-check-cfg=cfg(contact_exti, values(\"0\", \"1\", \"2\", \"3\", \"4\", \"9_5\", \"15_10\"))"
    );
    let edges = resolve(|role| match role {
        "tach" => Some(plan.feedback),
        "contact" => Some(plan.door),
        "key" => Some(plan.key),
        "lid" => plan.lid,
        _ => None,
    })
    .unwrap_or_else(|reason| panic!("{reason}"));
    for (mask, group) in GROUPS {
        if edges.mask & mask != 0 {
            println!("cargo:rustc-cfg=contact_exti={group:?}");
        }
    }

    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build directory"));
    let display = match plan.display {
        Some(route) => format!(
            "DMA{}_CH{}, {}",
            route.channel.controller,
            route.channel.channel,
            route.irq_name()
        ),
        None => String::new(),
    };
    use purifier_profiles::resources::{DISPATCH, EXECUTOR, INPUT};
    let binding = format!(
        "macro_rules! bind_schematic {{ ($($board:tt)*) => {{ super::pinout::bind_board! {{ {}; display: [{display}]; gate: ITR{}; priorities: P{INPUT}, P{DISPATCH}, P{EXECUTOR}; $($board)* }} }}; }}",
        edges.channels, plan.cutoff.trigger
    );
    std::fs::write(out.join("bindings.rs"), binding).expect("write resolved hardware bindings");
}

fn resolve(pad: impl Fn(&str) -> Option<ExtiRoute>) -> Result<Edges, String> {
    let mut occupied = [None; 16];
    let mut lines = 0;
    let mut channels = Vec::new();
    for role in ["tach", "contact", "key", "lid"] {
        let pin = match pad(role) {
            Some(pin) => pin,
            None if role == "lid" => continue,
            None => return Err(format!("missing GPIO pad for EXTI role {role}")),
        };
        let number = usize::from(pin.line);
        if number >= occupied.len() {
            return Err(format!("invalid EXTI line {number} for {role}"));
        }
        if let Some(other) = occupied[number].replace(role) {
            return Err(format!("EXTI{number} is shared by {other} and {role}"));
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

    fn line(line: u8) -> Option<ExtiRoute> {
        Some(ExtiRoute {
            line,
            irq: processors::resources::Irq(0),
        })
    }

    #[test]
    fn individual_and_shared_vectors_follow_the_pins() {
        let pads = |role: &str| match role {
            "tach" => line(0),
            "contact" => line(4),
            "key" => line(7),
            "lid" => line(5),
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
            "tach" => line(4),
            "contact" => line(4),
            _ => line(7),
        });
        assert_eq!(error.unwrap_err(), "EXTI4 is shared by tach and contact");
    }

    #[test]
    fn validates_required_pads_and_accepts_an_absent_lid() {
        assert!(resolve(|_| None).unwrap_err().contains("missing"));
        assert!(resolve(|_| line(16)).unwrap_err().contains("invalid"));
        assert!(
            resolve(|role| match role {
                "tach" => line(0),
                "contact" => line(4),
                "key" => line(10),
                _ => None,
            })
            .is_ok()
        );
    }
}
