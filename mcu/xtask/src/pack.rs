//! Extract ELF load data and pack it for the selected native transfer.
use crate::cargo::CargoOpts;
use crate::signature::{hex, sha256};
use anyhow::{Context, Result, bail, ensure};
use object::read::elf::ProgramHeader;
use purifier_profiles::memory::Region;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// File-backed data for formats whose executable has one contiguous extent.
/// The caller supplies the extent, envelope and erased-byte representation.
pub struct FlatLoad<'a> {
    base: u32,
    end: u32,
    parts: Vec<(u32, &'a [u8])>,
}

impl<'a> FlatLoad<'a> {
    pub fn new(program: Region, segments: &[(u32, &'a [u8])]) -> Result<Self> {
        let mut parts: Vec<_> = segments
            .iter()
            .copied()
            .filter(|(_, s)| !s.is_empty())
            .collect();
        parts.sort_by_key(|p| p.0);
        let mut end = program.start;
        for &(address, bytes) in &parts {
            ensure!(address >= program.start, "segment below APP_BASE");
            ensure!(address >= end, "load segments overlap");
            end = address
                .checked_add(u32::try_from(bytes.len())?)
                .context("segment address overflow")?;
            ensure!(
                end <= program.end(),
                "segment beyond slot or application extent"
            );
        }
        ensure!(
            parts.first().is_some_and(|p| p.0 == program.start),
            "first segment must start at APP_BASE"
        );
        Ok(Self {
            base: program.start,
            end,
            parts,
        })
    }

    pub fn len(&self) -> u32 {
        self.end - self.base
    }

    pub fn copy_into(&self, output: &mut [u8]) {
        for &(address, bytes) in &self.parts {
            let at = (address - self.base) as usize;
            output[at..at + bytes.len()].copy_from_slice(bytes);
        }
    }

    pub fn check_entry(&self, address: u32) -> Result<()> {
        ensure!(
            self.parts
                .iter()
                .any(|(start, data)| (*start..*start + data.len() as u32).contains(&address)),
            "reset vector must point into file-backed segment bytes"
        );
        Ok(())
    }
}

pub(super) fn segments(bytes: &[u8]) -> Result<Vec<(u32, &[u8])>> {
    let elf =
        object::read::elf::ElfFile32::<object::Endianness>::parse(bytes).context("parse ELF32")?;
    let endian = elf.endian();
    let mut segments = Vec::new();
    for p in elf.elf_program_headers() {
        if p.p_type(endian) != object::elf::PT_LOAD || p.p_filesz(endian) == 0 {
            continue;
        }
        let start = usize::try_from(p.p_offset(endian))?;
        let end = start
            .checked_add(usize::try_from(p.p_filesz(endian))?)
            .context("segment file range overflow")?;
        let data = bytes
            .get(start..end)
            .context("segment file range outside ELF")?;
        segments.push((p.p_paddr(endian), data));
    }
    Ok(segments)
}

/// Left by `sim-defects` in its copy of the sources.
pub const DEFECT: &str = "DEFECT";

/// Family operations for a product with an established native transfer format.
pub(crate) trait NativeImage {
    fn build(&self, opts: CargoOpts) -> Result<PathBuf>;
    fn filename(&self) -> String;
    fn pack_elf(&self, elf: &Path, out: &Path) -> Result<()>;
}

/// Build and pack the selected native image. A defect-injected source tree
/// may produce a test ELF alone.
pub fn pack(
    recipe: impl NativeImage,
    out: Option<PathBuf>,
    opts: CargoOpts,
) -> Result<(PathBuf, PathBuf)> {
    let root = crate::cargo::root()?;
    if root.join(DEFECT).exists() {
        bail!("these sources carry a deliberate defect, nothing is packed from them");
    }
    let elf = recipe.build(opts)?;
    let out = out.unwrap_or_else(|| root.join("target/pack").join(recipe.filename()));
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    recipe.pack_elf(&elf, &out)?;
    println!(
        "{} SHA-256 {}",
        out.display(),
        hex(&sha256(&fs::read(&out)?)?)
    );
    Ok((elf, out))
}

/// Check the finished bytes before replacing any previous file.
pub(super) fn write_image(out: &Path, image: &[u8]) -> Result<()> {
    refuse_source_paths(image)?;
    fs::write(out, image).with_context(|| format!("write {}", out.display()))
}

/// Refuse a file for a unit that holds a source path. The compiler puts one there for each
/// panic whose place the program can print. Most begin with the home directory of whoever
/// built the file, so the file would name that person and depend on that machine.
pub fn refuse_source_paths(file: &[u8]) -> Result<()> {
    // How such paths begin on macOS, Linux and Windows, or where Rust keeps sources.
    const PLACES: [&str; 6] = [
        "/Users/",
        "/home/",
        ":\\Users\\",
        "/.cargo/registry/",
        "/rustlib/src/",
        "/rustc/",
    ];
    for place in PLACES {
        if file.windows(place.len()).any(|w| w == place.as_bytes()) {
            bail!("the file holds a path of the machine that built it: {place}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use purifier_profiles::Target;

    const NATIVE_SLOT: Target = Target::Buffered(purifier_profiles::Model::Mb3.expect_buffered());
    const SLOT_LAYOUT: slot_image::Layout = NATIVE_SLOT.memory().slot();
    const APP_BASE: u32 = NATIVE_SLOT.memory().program.start;
    fn vectors() -> [u8; 12] {
        let mut bytes = [0u8; 12];
        bytes[..4].copy_from_slice(&0x2004_0000u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&(APP_BASE + 9).to_le_bytes());
        bytes
    }
    fn pack(segments: &[(u32, &[u8])]) -> Result<Vec<u8>> {
        crate::purifier::native_image(NATIVE_SLOT, segments)
    }
    #[test]
    fn a_file_with_a_path_of_the_build_machine_is_refused() {
        assert!(refuse_source_paths(b"vb4 stock-loader").is_ok());
        for path in [
            "/Users/somebody/firmware/src/main.rs",
            "/home/runner/work/main.rs",
            "C:\\Users\\somebody\\main.rs",
            "/opt/.cargo/registry/src/crate/lib.rs",
            "/usr/lib/rustlib/src/rust/library/core/src/option.rs",
            "/rustc/58cf8f9c/library/core/src/str/pattern.rs",
        ] {
            let error = refuse_source_paths(&[b"\0text", path.as_bytes()].concat());
            assert!(error.is_err(), "{path}");
        }
    }
    #[test]
    fn happy_path() {
        let bytes = vectors();
        let img = pack(&[(APP_BASE, &bytes)]).unwrap();
        assert_eq!(&img[0x200..0x20c], &bytes);
    }
    #[test]
    fn fills_gaps_with_ff() {
        let bytes = vectors();
        let data = [1, 2, 3];
        let img = pack(&[(APP_BASE, &bytes), (APP_BASE + 64, &data)]).unwrap();
        assert!(img[8..0x200].iter().all(|&b| b == 0xff));
        assert!(img[0x20c..0x240].iter().all(|&b| b == 0xff));
    }
    #[test]
    fn places_data_style_second_segment_at_load_address() {
        let bytes = vectors();
        let data = [1, 2, 3];
        let img = pack(&[(APP_BASE + 64, &data), (APP_BASE, &bytes)]).unwrap();
        assert_eq!(&img[0x240..0x243], &data);
    }
    #[test]
    fn rejects_segment_below_app_base() {
        assert!(
            pack(&[(APP_BASE - 1, &vectors())])
                .unwrap_err()
                .to_string()
                .contains("below APP_BASE")
        );
    }
    #[test]
    fn rejects_segment_beyond_slot() {
        assert!(
            pack(&[
                (APP_BASE, &vectors()),
                (SLOT_LAYOUT.slot_base + SLOT_LAYOUT.max_len - 1, &[1, 2])
            ])
            .unwrap_err()
            .to_string()
            .contains("beyond slot")
        );
    }
    #[test]
    fn rejects_overlapping_segments() {
        assert!(
            pack(&[(APP_BASE, &vectors()), (APP_BASE + 4, &[1])])
                .unwrap_err()
                .to_string()
                .contains("overlap")
        );
    }
    #[test]
    fn rejects_first_segment_not_at_app_base() {
        assert!(
            pack(&[(APP_BASE + 4, &vectors())])
                .unwrap_err()
                .to_string()
                .contains("first segment")
        );
    }
    #[test]
    fn pads_short_image_to_minimum() {
        let img = pack(&[(APP_BASE, &vectors())]).unwrap();
        assert_eq!(img.len(), 0x1004);
        assert!(img[0x20c..].iter().all(|&b| b == 0xff));
    }
    #[test]
    fn rounds_length_up_to_four() {
        let img = pack(&[(APP_BASE, &vectors()), (APP_BASE + 0x1000, &[1, 2, 3])]).unwrap();
        assert_eq!(img.len(), 0x1204);
        assert_eq!(img[0x1203], 0xff);
    }
    #[test]
    fn rejects_reset_vector_in_segment_gap() {
        let mut bytes = vectors();
        bytes[4..8].copy_from_slice(&(APP_BASE + 0x21).to_le_bytes());
        let err = pack(&[(APP_BASE, &bytes), (APP_BASE + 64, &[1, 2])]).unwrap_err();
        assert!(
            err.to_string()
                .contains("reset vector must point into file-backed segment bytes")
        );
    }
    #[test]
    fn rejects_reset_vector_in_minimum_padding() {
        let mut bytes = vectors();
        bytes[4..8].copy_from_slice(&(APP_BASE + 0x21).to_le_bytes());
        let err = pack(&[(APP_BASE, &bytes)]).unwrap_err();
        assert!(
            err.to_string()
                .contains("reset vector must point into file-backed segment bytes")
        );
    }
    #[test]
    fn accepts_reset_vector_in_second_segment() {
        let mut bytes = vectors();
        bytes[4..8].copy_from_slice(&(APP_BASE + 0x41).to_le_bytes());
        let img = pack(&[(APP_BASE, &bytes), (APP_BASE + 64, &[1, 2])]).unwrap();
        assert!(slot_image::verify(&img, &SLOT_LAYOUT).is_ok());
    }
    #[test]
    fn output_verifies() {
        let img = pack(&[(APP_BASE, &vectors())]).unwrap();
        assert!(slot_image::verify(&img, &SLOT_LAYOUT).is_ok());
    }
}
