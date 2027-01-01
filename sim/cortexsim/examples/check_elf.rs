//! Run each release ELF to the end of board initialization, then invoke
//! the linked motor driver and interrupt handlers on buffered boards.
//! For polled boards, read the clock and bus registers after startup.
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
#[path = "check_elf/segments.rs"]
mod segments;

use purifier_profiles::{BufferedModel, Target};

use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../mcu/target");
    let mut models = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                let ids = BufferedModel::all()
                    .map(BufferedModel::id)
                    .collect::<Vec<_>>();
                println!("Usage: check_elf [--target-dir DIR] [MODEL ...]");
                println!("Default motor and clock probes: {}", ids.join(" "));
                println!(
                    "Explicit clock probes: {}",
                    Target::all()
                        .filter(|target| target.polled().is_some())
                        .map(Target::id)
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                return;
            }
            "--target-dir" => dir = args.next().expect("expected target directory").into(),
            id => models.push(id.parse::<Target>().expect("unknown product")),
        }
    }
    if models.is_empty() {
        models.extend(BufferedModel::all().map(Target::Buffered));
    }
    let mut nm = None;
    for target in models {
        let Target::Buffered(model) = target else {
            let path = dir
                .join(target.id())
                .join("thumbv6m-none-eabi/release/purifier");
            segments::divisors(target.id(), &path);
            println!(
                "PASS {} clocks=48MHz deadline=20 sha256={}",
                target.id(),
                linked::digest(&path)
            );
            continue;
        };
        // Fixture lookup must not follow a potentially wrong production wiring assignment.
        let board = model.id();
        let p = profile::for_board(board);
        let path = dir
            .join(model.id())
            .join("thumbv7em-none-eabihf/release/purifier");
        let mut probe = machine::Probe::boot(p, &path, nm.get_or_insert_with(linked::llvm_nm));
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
