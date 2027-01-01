//! Compile only the selected entry stubs and update receiver. The application
//! and the peripheral crate import this build helper to agree on the same ABI.
use purifier_profiles::boot::{Boot, Entry, Receiver, Transfer};

/// Emit the settings used by the board and application build scripts.
pub fn select(boot: Option<Boot>) {
    println!("cargo:rustc-check-cfg=cfg(loader_entry, values(\"call\", \"reset\"))");
    println!(
        "cargo:rustc-check-cfg=cfg(update_receiver, values(\"slot_flag\", \"application\", \"page_mark\"))"
    );
    println!("cargo:rustc-check-cfg=cfg(slot_image)");
    if let Some(boot) = boot {
        for setting in bindings(boot) {
            println!("cargo:rustc-cfg={setting}");
        }
    }
}

/// The ABI determines the first safe location for counting attempts.
/// The diagnostic and contact history never select code or an image format.
pub fn bindings(boot: Boot) -> impl Iterator<Item = &'static str> {
    let entry = match boot.entry {
        Entry::Call => r#"loader_entry="call""#,
        Entry::Reset => r#"loader_entry="reset""#,
    };
    let receiver = match boot.receiver {
        Receiver::SlotFlag => r#"update_receiver="slot_flag""#,
        Receiver::Application => r#"update_receiver="application""#,
        Receiver::PageMark => r#"update_receiver="page_mark""#,
    };
    [entry, receiver]
        .into_iter()
        .chain((boot.transfer == Transfer::Slot).then_some("slot_image"))
}
