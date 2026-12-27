//! Pack the application into the one file of its board.
use crate::{board::Board, cargo::CargoOpts};
use anyhow::{Context, Result, bail};
use object::read::elf::ProgramHeader;
use slot_image::Layout;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Assemble, seal and validate a slot image from physical load segments.
pub fn slot_from_segments(
    segments: &[(u32, &[u8])],
    layout: &Layout,
    app_base: u32,
) -> Result<Vec<u8>> {
    if layout.slot_base.checked_add(layout.vector_offset) != Some(app_base) {
        bail!("APP_BASE must match the slot vector offset");
    }
    let slot_end = layout
        .slot_base
        .checked_add(layout.max_len)
        .context("slot end overflow")?;
    let mut segments: Vec<_> = segments
        .iter()
        .copied()
        .filter(|(_, data)| !data.is_empty())
        .collect();
    segments.sort_by_key(|(address, _)| *address);
    for (address, data) in &segments {
        if *address < app_base {
            bail!("segment below APP_BASE");
        }
        let len = u32::try_from(data.len()).context("segment length overflow")?;
        let end = address.checked_add(len).context("segment end overflow")?;
        if end > slot_end {
            bail!("segment beyond slot");
        }
    }
    if segments
        .first()
        .is_none_or(|(address, _)| *address != app_base)
    {
        bail!("first segment must start at APP_BASE");
    }
    let mut last_end = app_base;
    for (address, data) in &segments {
        if *address < last_end {
            bail!("segments overlap");
        }
        last_end = address
            .checked_add(u32::try_from(data.len())?)
            .context("segment end overflow")?;
    }
    let len = last_end
        .checked_sub(layout.slot_base)
        .context("APP_BASE below slot")?
        .max(slot_image::MIN_LEN)
        .checked_add(3)
        .context("image length overflow")?
        & !3;
    if len > layout.max_len {
        bail!("padded image beyond slot");
    }
    let mut image = vec![0xff; usize::try_from(len)?];
    for (address, data) in &segments {
        let offset = usize::try_from(
            address
                .checked_sub(layout.slot_base)
                .context("segment below slot")?,
        )?;
        image[offset..offset + data.len()].copy_from_slice(data);
    }
    slot_image::seal(&mut image, layout).context("seal slot image")?;
    let vector = usize::try_from(layout.vector_offset)?;
    let reset = u32::from_le_bytes(image[vector + 4..vector + 8].try_into()?) & !1;
    if !segments.iter().any(|(address, data)| {
        let end = address + u32::try_from(data.len()).expect("segment length already checked");
        (*address..end).contains(&reset)
    }) {
        bail!("reset vector must point into file-backed segment bytes");
    }
    Ok(image)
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

/// Build the one file of a board. A copy of the sources with a deliberate
/// defect is refused: nothing built from it can leave the test.
pub fn pack(board: Board, out: Option<PathBuf>, opts: CargoOpts) -> Result<(PathBuf, PathBuf)> {
    let root = crate::cargo::root()?;
    if root.join(DEFECT).exists() {
        bail!("these sources carry a deliberate defect, nothing is packed from them");
    }
    let elf = crate::cargo::build(board, opts)?;
    let compatibility_copy = out.is_none() && board == Board::Mb3;
    let out = out.unwrap_or_else(|| root.join("target/pack").join(crate::board::file(board)));
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    match board {
        t if t.hardware().reference() != crate::board::Board::Mb3 => {
            crate::product::pack(t, &elf, &out)?
        }
        _ => pack_slot(&elf, &out)?,
    }
    if compatibility_copy {
        // Existing ESP32 packaging clients consume this exact path.
        fs::copy(&out, out.with_file_name("app-3h.slot.bin"))?;
    }
    println!("{} SHA-256 {}", out.display(), sha256(&out)?);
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

/// Digest of a file, from the tool of the system.
fn sha256(path: &Path) -> Result<String> {
    let out = Command::new("openssl")
        .args(["dgst", "-sha256", "-r"])
        .arg(path)
        .output()
        .context("run openssl")?;
    let text = String::from_utf8_lossy(&out.stdout);
    match text.split_whitespace().next() {
        Some(digest) if digest.len() == 64 => Ok(digest.to_owned()),
        _ => bail!("no SHA-256 of {}", path.display()),
    }
}

fn pack_slot(elf_path: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(elf_path).with_context(|| format!("read {}", elf_path.display()))?;
    crate::vectors::check(&bytes)?;
    crate::startup::check(&bytes)?;
    let segments = segments(&bytes)?;
    let layout = &purifier_boards::flash_map::SLOT_LAYOUT;
    let image = slot_from_segments(&segments, layout, purifier_boards::flash_map::APP_BASE)?;
    write_image(out, &image)?;
    let written = fs::read(out).with_context(|| format!("read back {}", out.display()))?;
    let header = slot_image::verify(&written, layout).context("verify written image")?;
    let vector = usize::try_from(layout.vector_offset)?;
    let sp = u32::from_le_bytes(written[vector..vector + 4].try_into()?);
    let reset = u32::from_le_bytes(written[vector + 4..vector + 8].try_into()?);
    println!("path: {}", out.display());
    println!("length: {:#x} ({})", header.len, header.len);
    println!("CRC: {:#010x}", header.crc);
    println!("initial SP: {sp:#010x}");
    println!("reset vector: {reset:#010x}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use purifier_boards::flash_map::{APP_BASE, SLOT_LAYOUT};
    fn vectors() -> [u8; 12] {
        let mut bytes = [0u8; 12];
        bytes[..4].copy_from_slice(&0x2004_0000u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&(APP_BASE + 9).to_le_bytes());
        bytes
    }
    fn pack(segments: &[(u32, &[u8])]) -> Result<Vec<u8>> {
        slot_from_segments(segments, &SLOT_LAYOUT, APP_BASE)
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
