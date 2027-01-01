//! Unsigned CI downloads. Build each transfer from its own audited ELF so
//! selectors with identical envelopes cannot pick up a sibling's binary.
use crate::{
    cargo::{self, CargoOpts},
    pack,
    signature::{hex, sha256},
};
use anyhow::{Result, ensure};
use purifier_profiles::Target;
use serde_json::json;
use std::{fs, path::Path};

pub fn collect(out: &Path, opts: CargoOpts) -> Result<()> {
    fs::create_dir_all(out)?;
    ensure!(
        fs::read_dir(out)?.next().is_none(),
        "expected an empty artifact directory"
    );
    let mut images = Vec::new();
    let mut sums = String::new();
    for target in Target::all() {
        let id = target.id();
        let (_, path) = pack::pack(target, None, opts)?;
        let transfer = fs::read(path)?;
        let program = target.verify(&transfer)?;
        let native = format!("{id}.transfer.bin");
        let raw = format!("{id}.application.bin");
        for (name, data) in [(&native, transfer.as_slice()), (&raw, program)] {
            fs::write(out.join(name), data)?;
            sums += &format!("{}  {name}\n", hex(&sha256(data)?));
        }
        images.push(json!({
            "selector": id, "transfer": native, "transfer_bytes": transfer.len(),
            "vector_offset_in_transfer": target.vector_offset(),
            "application": raw, "application_bytes": program.len(),
            "vector_base": format!("{:#010x}", target.base()),
            "end_exclusive": format!("{:#010x}", target.base() as usize + program.len()),
        }));
    }
    let manifest = json!({
        "version": env!("CARGO_PKG_VERSION"), "build": cargo::commit(),
        "purpose": "unsigned development only", "images": images,
    });
    fs::write(
        out.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    fs::write(out.join("SHA256SUMS"), sums)?;
    fs::write(out.join("README.txt"), include_str!("artifacts.txt"))?;
    Ok(())
}
