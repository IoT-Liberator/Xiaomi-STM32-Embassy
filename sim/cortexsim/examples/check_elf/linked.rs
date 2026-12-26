//! The optimized firmware returns Ports indirectly. Locate the motor inside
//! it from DWARF instead of copying a Rust layout into the register probe.
use gimli::{self as dw, Dwarf, EndianSlice, LittleEndian};
use object::{Object, ObjectSection};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
};

pub fn motor_offset(bytes: &[u8]) -> u32 {
    let elf = object::File::parse(bytes).expect("linked ELF");
    let dwarf = Dwarf::load(|id| {
        let data = elf
            .section_by_name(id.name())
            .map(|s| s.data().unwrap())
            .unwrap_or_default();
        Ok::<_, dw::Error>(EndianSlice::new(data, LittleEndian))
    })
    .unwrap();
    let mut units = dwarf.units();
    while let Some(header) = units.next().unwrap() {
        let unit = dwarf.unit(header).unwrap();
        let mut entries = unit.entries();
        let mut ports_depth = None;
        while let Some(entry) = entries.next_dfs().unwrap() {
            if ports_depth.is_some_and(|depth| entry.depth() <= depth) {
                ports_depth = None;
            }
            if !matches!(entry.tag(), dw::DW_TAG_structure_type | dw::DW_TAG_member) {
                continue;
            }
            let Some(name) = entry.attr_value(dw::DW_AT_name) else {
                continue;
            };
            let name = dwarf.attr_string(&unit, name).unwrap();
            if entry.tag() == dw::DW_TAG_structure_type && name.slice() == b"Ports" {
                ports_depth = Some(entry.depth());
            } else if entry.tag() == dw::DW_TAG_member
                && ports_depth == Some(entry.depth() - 1)
                && name.slice() == b"motor"
            {
                let location = entry
                    .attr_value(dw::DW_AT_data_member_location)
                    .expect("motor offset");
                return u32::try_from(location.udata_value().unwrap()).unwrap();
            }
        }
    }
    panic!("Ports.motor was not found in the ELF debug information")
}

fn output(cmd: &mut Command) -> String {
    let result = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        result.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

pub fn llvm_nm() -> PathBuf {
    // Resolve llvm-tools from the same pinned toolchain as the board ELFs.
    let mcu = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mcu");
    let sysroot = output(
        Command::new("rustc")
            .current_dir(mcu.as_path())
            .args(["--print", "sysroot"]),
    );
    let version = output(Command::new("rustc").current_dir(mcu.as_path()).arg("-vV"));
    let host = version
        .lines()
        .find_map(|s| s.strip_prefix("host: "))
        .unwrap();
    let tool = Path::new(sysroot.trim())
        .join("lib/rustlib")
        .join(host)
        .join("bin/llvm-nm")
        .with_extension(std::env::consts::EXE_EXTENSION);
    if tool.is_file() {
        tool
    } else {
        "llvm-nm".into()
    }
}

pub fn symbols(nm: &Path, path: &Path) -> HashMap<String, u32> {
    let names = output(Command::new(nm).arg("-C").arg(path));
    names
        .lines()
        .filter_map(|s| {
            let (addr, rest) = s.split_once(' ')?;
            let (kind, name) = rest.split_once(' ')?;
            if !matches!(kind, "t" | "T" | "b" | "B" | "d" | "D") {
                return None;
            }
            Some((name.into(), u32::from_str_radix(addr, 16).unwrap()))
        })
        .collect()
}

pub fn digest(path: &Path) -> String {
    output(
        Command::new("openssl")
            .args(["dgst", "-sha256", "-r"])
            .arg(path),
    )
    .split_whitespace()
    .next()
    .unwrap()
    .into()
}
