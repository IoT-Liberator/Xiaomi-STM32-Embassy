//! Authentication and native transfer extraction. A trusted public key proves
//! origin. Release eligibility and the production key pin belong in release.rs.
use crate::{
    board::{BufferedModel, Target},
    signature::{P256, hex, public_key, sha256, verify},
};
use anyhow::{Context, Result, bail, ensure};
use purifier_profiles::Model;
use purifier_profiles::boot::Transfer;
use std::{fs, io::Write, path::Path};

/// The signature block in the header, the part of it that is signed, and the content.
pub(crate) const BLOCK: std::ops::Range<usize> = 0x08..0x88;
pub(crate) const MESSAGE: std::ops::Range<usize> = 0x08..0x48;
pub(crate) const CONTENT: usize = 0x200;

/// A borrowed native image cannot be rematerialized with a different header.
pub struct Package<'a> {
    pub board: BufferedModel,
    pub version: [u16; 3],
    pub build: u32,
    pub format: u16,
    pub native: &'a [u8],
}

impl Package<'_> {
    /// Unit records fingerprint the packer's output. A v1 slot carries the
    /// signature in its native header. Restore the packer's header only on a
    /// private copy for hashing. Transfer the authenticated bytes unchanged.
    pub fn bench_digest(&self) -> Result<String> {
        if self.format == 1 && Target::Buffered(self.board).transfer() == Transfer::Slot {
            let mut original = self.native.to_vec();
            original[BLOCK].fill(0xff);
            slot_image::seal(&mut original, &Target::Buffered(self.board).memory().slot())?;
            return Ok(hex(&sha256(&original)?));
        }
        Ok(hex(&sha256(self.native)?))
    }
}

/// Distribution identifiers have a stable wire order independent of the catalogue.
fn product(kind: u8) -> Result<BufferedModel> {
    Ok(match kind {
        1 => Model::Mb3.expect_buffered(),
        2 => Model::Meb1.expect_buffered(),
        3 => Model::Mb5.expect_buffered(),
        4 => Model::Vb4.expect_buffered(),
        5 => Model::Za1.expect_buffered(),
        _ => bail!("signed for an unknown kind of file: {kind}"),
    })
}

/// The v1 slot used a single header for both signing and boot. Its transfer
/// starts at byte zero. All other v1 packages and every v2 package have
/// an external 512-byte envelope. The v2 slot still starts with its own
/// native 512-byte header after the envelope.
pub fn authenticate<'a>(signed: &'a [u8], key: &[u8]) -> Result<Package<'a>> {
    ensure!(
        signed.len() >= CONTENT && &signed[8..12] == b"MSIG",
        "not signed: an updater does not take it"
    );
    ensure!(key.starts_with(&P256), "expected a P-256 public key");
    let word = |at: usize| u32::from_le_bytes(signed[at..at + 4].try_into().expect("four bytes"));
    let half = |at: usize| u16::from_le_bytes([signed[at], signed[at + 1]]);
    ensure!(
        signed[0x0f] == 1
            && half(0x16) == 0
            && signed[BLOCK.end..CONTENT].iter().all(|b| *b == 0xff),
        "a header of another form"
    );
    ensure!(
        word(0x04) as usize == signed.len() && word(0x1c) == word(0x04),
        "the header names another length"
    );
    ensure!(
        word(0) != 0 && word(0) == slot_image::crc(&signed[8..]),
        "the CRC of the header is wrong"
    );
    ensure!(
        signed[0x28..0x48] == sha256(&signed[CONTENT..])?,
        "the signature is for another content"
    );
    ensure!(
        signed[0x20..0x28] == sha256(&key[P256.len()..])?[..8],
        "signed with another key"
    );
    verify(&signed[MESSAGE], &signed[MESSAGE.end..BLOCK.end], key)?;

    let board = product(signed[0x0e])?;
    let format = half(0x0c);
    let slot = Target::Buffered(board).transfer() == Transfer::Slot;
    let native = match (format, slot) {
        (1, true) => signed,
        (1 | 2, _) => &signed[CONTENT..],
        _ => bail!("unsupported MSIG format {format}"),
    };
    let code = board.verify(native).context("invalid native image")?;
    if format == 2 {
        if slot {
            ensure!(
                native[8..CONTENT].iter().all(|&b| b == 0xff),
                "non-native slot header"
            );
        } else {
            // Different products can have identical vector ranges and CRCs.
            for candidate in BufferedModel::all() {
                if Target::Buffered(candidate).transfer() == Transfer::Slot {
                    continue;
                }
                let marker = format!("{} stock-loader", candidate.id());
                let present = code.windows(marker.len()).any(|w| w == marker.as_bytes());
                ensure!(present == (candidate == board), "wrong product marker");
            }
        }
    }
    Ok(Package {
        board,
        format,
        native,
        version: [half(0x10), half(0x12), half(0x14)],
        build: word(0x18),
    })
}

/// Offline verification with an explicitly chosen key confers no release eligibility.
pub fn extract(expected: Target, path: &Path, pem: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(path)?;
    let package = authenticate(&bytes, &public_key(&fs::read(pem)?)?)?;
    ensure!(
        Target::Buffered(package.board) == expected,
        "package addresses a different product"
    );
    fs::File::create_new(out)?.write_all(package.native)?;
    println!(
        "{} MSIG v{} native {} bytes SHA-256 {}",
        expected.id(),
        package.format,
        package.native.len(),
        hex(&sha256(package.native)?)
    );
    Ok(())
}
