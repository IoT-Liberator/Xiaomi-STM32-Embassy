//! Compile only the selected entry stubs and update receiver. The application
//! and the peripheral crate import this build helper to agree on the same ABI.
use purifier_models::boot::{Boot, Entry, Receiver, Transfer};

pub fn select(boot: Option<Boot>) {
    println!("cargo:rustc-check-cfg=cfg(loader_entry, values(\"call\", \"reset\"))");
    println!(
        "cargo:rustc-check-cfg=cfg(update_receiver, values(\"slot_flag\", \"application\", \"page_mark\"))"
    );
    println!("cargo:rustc-check-cfg=cfg(slot_image)");
    let Some(boot) = boot else { return };
    let entry = match boot.entry {
        Entry::Call => "call",
        Entry::Reset => "reset",
    };
    let receiver = match boot.receiver {
        Receiver::SlotFlag => "slot_flag",
        Receiver::Application => "application",
        Receiver::PageMark => "page_mark",
    };
    println!("cargo:rustc-cfg=loader_entry=\"{entry}\"");
    println!("cargo:rustc-cfg=update_receiver=\"{receiver}\"");
    if boot.transfer == Transfer::Slot {
        println!("cargo:rustc-cfg=slot_image");
    }
}
