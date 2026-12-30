//! Run each release ELF to the end of board initialization, then invoke
//! the linked motor driver and interrupt handlers under CortexSim.
//! From sim/cortexsim, after building the boards with xtask:
//! cargo run --locked --release --example check_elf [-- MODEL ...]
//! The probe depends on the Rust release ABI, DWARF and llvm-tools. It
//! checks programmed registers. It does not simulate physical fan motion.
#[path = "check_elf/checks.rs"]
mod checks;
#[path = "check_elf/linked.rs"]
mod linked;
#[path = "check_elf/machine.rs"]
mod machine;
#[path = "check_elf/profile.rs"]
mod profile;

use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../mcu/target");
    let mut models = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                let ids = purifier_models::Model::ALL.map(purifier_models::Model::id);
                println!("Usage: check_elf [--target-dir DIR] [MODEL ...]");
                println!("Models (default all): {}", ids.join(" "));
                return;
            }
            "--target-dir" => dir = args.next().expect("expected target directory").into(),
            id => models.push(
                id.parse::<purifier_models::Model>()
                    .expect("unknown product"),
            ),
        }
    }
    if models.is_empty() {
        models.extend(purifier_models::Model::ALL);
    }
    let nm = linked::llvm_nm();
    for model in models {
        let board = model.hardware().reference().id();
        let p = profile::PROFILES
            .iter()
            .find(|p| p.id == board)
            .expect("register profile");
        let path = dir
            .join(model.id())
            .join("thumbv7em-none-eabihf/release/purifier");
        let mut probe = machine::Probe::boot(p, &path, &nm);
        probe.pins();
        probe.divisors();
        probe.motor();
        println!(
            "PASS {} pins={} motor={} fg=225 contacts={} deadline=20 sha256={}",
            model.id(),
            p.pin_count,
            p.rpm.len(),
            1 + usize::from(p.lines.2.is_some()),
            linked::digest(&path)
        );
    }
}
