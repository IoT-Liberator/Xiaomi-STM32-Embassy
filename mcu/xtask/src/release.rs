//! What a release carries: the signed copies of files that ran on a unit, the public
//! key and the checksums. An updater on the ESP32 takes nothing else.
use crate::board::Board;
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// SHA-256 of the DER form of the public key that releases are signed for.
const KEY: &str = "c7aa9dd6aa8951b520307c19a02a3c88834f4e42988aeafef1a04c260e715487";
/// DER of a P-256 public key up to its point (RFC 5480).
const P256: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];
/// The signature block in the header, the part of it that is signed, and the content.
const BLOCK: std::ops::Range<usize> = 0x08..0x88;
const MESSAGE: std::ops::Range<usize> = 0x08..0x48;
const CONTENT: usize = 0x200;

/// Run openssl and give it `input`. Nothing here reads a private key.
fn openssl(args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    let mut child = Command::new("openssl")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("run openssl")?;
    // It may end before it has read everything. Its exit code says what that means.
    let _ = child
        .stdin
        .take()
        .context("no way into openssl")?
        .write_all(input);
    let out = child.wait_with_output()?;
    ensure!(out.status.success(), "openssl {} failed", args[0]);
    Ok(out.stdout)
}

fn sha256(data: &[u8]) -> Result<[u8; 32]> {
    let out = openssl(&["dgst", "-sha256", "-binary"], data)?;
    out.try_into()
        .map_err(|_| anyhow::anyhow!("no SHA-256 from openssl"))
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// A row of the table of unit runs.
struct Run {
    version: String,
    commit: String,
}

fn ran(table: &str, board: Board, digest: &str) -> Option<Run> {
    table.lines().find_map(|line| {
        let cells: Vec<&str> = line
            .split('|')
            .map(|c| c.trim().trim_matches('`'))
            .collect();
        match cells.as_slice() {
            ["", _, id, version, commit, _, sha, ""] if *id == board.id() && *sha == digest => {
                Some(Run {
                    version: (*version).to_owned(),
                    commit: (*commit).to_owned(),
                })
            }
            _ => None,
        }
    })
}

/// r and s as the DER that openssl wants.
fn der(rs: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    for half in rs.chunks(32) {
        let zeros = half.iter().take_while(|b| **b == 0).count().min(31);
        let pad = half[zeros] & 0x80 != 0;
        let len = 32 - zeros + usize::from(pad);
        body.extend([2, u8::try_from(len).expect("at most 33")]);
        body.extend(pad.then_some(0));
        body.extend(&half[zeros..]);
    }
    let mut out = vec![0x30, u8::try_from(body.len()).expect("at most 70")];
    out.extend(body);
    out
}

/// The file as the packer wrote it, from its signed copy.
fn unsigned(signed: &[u8]) -> Result<(Board, Vec<u8>)> {
    let kind = signed
        .get(BLOCK)
        .filter(|b| b.starts_with(b"MSIG\x01\x00"))
        .map(|b| b[6]);
    match kind {
        Some(1) => {
            // The 3H's own header has room for the block, and its CRC covers it.
            let mut file = signed.to_vec();
            file[BLOCK].fill(0xff);
            slot_image::seal(&mut file, &board_3h::flash_map::SLOT_LAYOUT)
                .context("not a 3H file")?;
            Ok((Board::Mb3, file))
        }
        Some(4) => {
            let file = signed.get(CONTENT..).context("too short")?.to_vec();
            slot_image::product::Target::Vb4
                .verify(&file)
                .context("not a 4 Pro file")?;
            Ok((Board::Vb4, file))
        }
        Some(kind) => bail!("signed for an unknown kind of file: {kind}"),
        None => bail!("not signed: an updater does not take it"),
    }
}

/// Check a signed copy, as the updater does and against the table. Its name in the release.
/// Updaters fetch `<board>.signed.bin` of a release. Its tag and the signature have the
/// version.
fn check(signed: &[u8], key: &[u8], table: &str) -> Result<String> {
    let (board, file) = unsigned(signed)?;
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
        word(0) == slot_image::crc(&signed[8..]),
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

    crate::pack::refuse_source_paths(&file)?;
    let digest = hex(&sha256(&file)?);
    let Some(run) = ran(table, board, &digest) else {
        bail!(
            "{digest} did not run on a real {}: docs/UNITS.md has no such file",
            board.id()
        );
    };
    let version = format!("{}.{}.{}", half(0x10), half(0x12), half(0x14));
    let build = format!("{:08x}", word(0x18));
    ensure!(
        version == run.version && run.commit.starts_with(&build),
        "signed as {version}+{build}, docs/UNITS.md has {} of {}",
        run.version,
        run.commit
    );
    Ok(format!("{}.signed.bin", board.id()))
}

/// The ECDSA signature. openssl takes key and signature from files only.
fn verify(message: &[u8], rs: &[u8], key: &[u8]) -> Result<()> {
    let dir = Scratch::new()?;
    let (k, s) = (dir.0.join("key.der"), dir.0.join("signature.der"));
    fs::write(&k, key)?;
    fs::write(&s, der(rs))?;
    let text = |p: &Path| p.to_str().map(str::to_owned).context("path");
    openssl(
        &[
            "dgst",
            "-sha256",
            "-keyform",
            "DER",
            "-verify",
            &text(&k)?,
            "-signature",
            &text(&s)?,
        ],
        message,
    )
    .context("the signature is wrong")?;
    Ok(())
}

/// A directory that goes away again.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("xtask-release-{}-{n}", std::process::id()));
        fs::create_dir(&dir).with_context(|| format!("create {}", dir.display()))?;
        Ok(Self(dir))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn public_key(pem: &[u8]) -> Result<Vec<u8>> {
    let der = openssl(&["pkey", "-pubin", "-outform", "DER"], pem).context("not a public key")?;
    ensure!(
        der.starts_with(&P256) && der.len() == P256.len() + 65,
        "not a P-256 key"
    );
    Ok(der)
}

/// Fill the empty directory `out` with what a release carries. Nothing is written before
/// every file has passed.
pub fn release(files: &[PathBuf], key: &Path, out: &Path) -> Result<()> {
    let table = fs::read_to_string(crate::cargo::root()?.join("../docs/UNITS.md"))
        .context("read the table of unit runs")?;
    let pem = fs::read(key).with_context(|| format!("read {}", key.display()))?;
    let key = public_key(&pem)?;
    ensure!(
        hex(&sha256(&key)?) == KEY,
        "not the public key of the releases"
    );
    let mut parts = Vec::new();
    for path in files {
        let data = fs::read(path).with_context(|| format!("read {}", path.display()))?;
        let name = check(&data, &key, &table).with_context(|| path.display().to_string())?;
        ensure!(parts.iter().all(|(n, _)| *n != name), "{name} twice");
        parts.push((name, data));
    }
    parts.push(("mcu-signing-key.pub.pem".to_owned(), pem));
    fs::create_dir_all(out)?;
    ensure!(
        fs::read_dir(out)?.next().is_none(),
        "{} is not empty",
        out.display()
    );
    let mut sums = String::new();
    for (name, data) in &parts {
        fs::write(out.join(name), data)?;
        sums += &format!("{}  {name}\n", hex(&sha256(data)?));
    }
    fs::write(out.join("SHA256SUMS"), &sums)?;
    print!("{sums}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key pair for one test, and its public half.
    struct Signer(Scratch, Vec<u8>);
    impl Signer {
        fn new() -> Self {
            let dir = Scratch::new().unwrap();
            let pem = openssl(
                &[
                    "genpkey",
                    "-algorithm",
                    "EC",
                    "-pkeyopt",
                    "ec_paramgen_curve:P-256",
                ],
                &[],
            )
            .unwrap();
            fs::write(dir.0.join("test.pem"), &pem).unwrap();
            let public = openssl(&["pkey", "-pubout", "-outform", "DER"], &pem).unwrap();
            Self(dir, public)
        }
        /// The signed copy of a header with content, as the signing tool makes it.
        fn sign(&self, mut image: Vec<u8>, kind: u8, version: [u16; 3], build: u32) -> Vec<u8> {
            let len = u32::try_from(image.len()).unwrap();
            image[4..8].copy_from_slice(&len.to_le_bytes());
            let mut m = b"MSIG\x01\x00".to_vec();
            m.extend([kind, 1]);
            m.extend(version.iter().chain(&[0]).flat_map(|v| v.to_le_bytes()));
            m.extend(build.to_le_bytes());
            m.extend(len.to_le_bytes());
            m.extend(&sha256(&self.1[P256.len()..]).unwrap()[..8]);
            m.extend(sha256(&image[CONTENT..]).unwrap());
            let path = self.0.0.join("test.pem");
            let der = openssl(&["dgst", "-sha256", "-sign", path.to_str().unwrap()], &m).unwrap();
            let mut rest = &der[2..];
            for _ in 0..2 {
                let (number, after) = rest[2..].split_at(rest[1].into());
                let number = &number[number.len().saturating_sub(32)..];
                m.extend(std::iter::repeat_n(0, 32 - number.len()));
                m.extend(number);
                rest = after;
            }
            image[BLOCK].copy_from_slice(&m);
            crc(&mut image);
            image
        }
    }
    fn crc(image: &mut [u8]) {
        let crc = slot_image::crc(&image[8..]);
        image[..4].copy_from_slice(&crc.to_le_bytes());
    }

    fn mb3() -> Vec<u8> {
        use board_3h::flash_map::{APP_BASE, SLOT_LAYOUT};
        let mut code = [0; 64];
        code[..4].copy_from_slice(&0x2004_0000_u32.to_le_bytes());
        code[4..8].copy_from_slice(&(APP_BASE + 9).to_le_bytes());
        crate::pack::slot_from_segments(&[(APP_BASE, &code)], &SLOT_LAYOUT, APP_BASE).unwrap()
    }
    fn product(target: slot_image::product::Target) -> Vec<u8> {
        let mut file = vec![0; target.transfer_len(64).unwrap()];
        file[..4].copy_from_slice(&0x2000_c000_u32.to_le_bytes());
        file[4..8].copy_from_slice(&(target.base() + 9).to_le_bytes());
        target.seal(&mut file, 64).unwrap();
        file
    }
    fn vb4() -> Vec<u8> {
        product(slot_image::product::Target::Vb4)
    }
    fn wrapped(file: &[u8]) -> Vec<u8> {
        [&[0xff; CONTENT], file].concat()
    }
    const COMMIT: &str = "d4c6150b4d4d362eb12e030e5eea318ac4d90fa5";
    const BUILD: u32 = 0xd4c6_150b;
    fn row(id: &str, file: &[u8]) -> String {
        let digest = hex(&sha256(file).unwrap());
        format!(
            "| Name | `{id}` | 0.9.4 | `{COMMIT}` | {} | `{digest}` |\n",
            file.len()
        )
    }
    fn why(signed: &[u8], key: &[u8], table: &str) -> String {
        format!("{:#}", check(signed, key, table).unwrap_err())
    }

    #[test]
    fn a_signed_copy_of_a_file_that_ran_is_taken() {
        let signer = Signer::new();
        let table = row("mb3", &mb3()) + &row("vb4", &vb4());
        // Often enough to meet short numbers in the signature too.
        for _ in 0..8 {
            let signed = signer.sign(mb3(), 1, [0, 9, 4], BUILD);
            assert_eq!(check(&signed, &signer.1, &table).unwrap(), "mb3.signed.bin");
        }
        let signed = signer.sign(wrapped(&vb4()), 4, [0, 9, 4], BUILD);
        assert_eq!(check(&signed, &signer.1, &table).unwrap(), "vb4.signed.bin");
    }

    #[test]
    fn an_unsigned_file_is_refused() {
        let key = Signer::new().1;
        let table = row("mb3", &mb3()) + &row("vb4", &vb4());
        for file in [mb3(), vb4(), vec![], vec![0xff; 16]] {
            assert!(why(&file, &key, &table).contains("not signed"));
        }
    }

    #[test]
    fn another_key_is_refused() {
        let (ours, other) = (Signer::new(), Signer::new());
        let table = row("mb3", &mb3());
        let mut signed = other.sign(mb3(), 1, [0, 9, 4], BUILD);
        assert!(why(&signed, &ours.1, &table).contains("another key"));
        // It calls itself ours.
        signed[0x20..0x28].copy_from_slice(&sha256(&ours.1[P256.len()..]).unwrap()[..8]);
        crc(&mut signed);
        assert!(why(&signed, &ours.1, &table).contains("the signature is wrong"));
    }

    #[test]
    fn a_change_after_signing_is_refused() {
        let signer = Signer::new();
        let table = row("mb3", &mb3());
        let signed = signer.sign(mb3(), 1, [0, 9, 4], BUILD);
        let with = |at: usize, fix: bool| {
            let mut file = signed.clone();
            file[at] ^= 1;
            if fix {
                crc(&mut file);
            }
            why(&file, &signer.1, &table)
        };
        assert!(with(0x300, false).contains("CRC"));
        assert!(with(0x300, true).contains("another content"));
        assert!(with(0x10, true).contains("the signature is wrong"));
        assert!(with(0x50, true).contains("the signature is wrong"));
        assert!(with(0x100, true).contains("another form"));
        assert!(with(0x1c, true).contains("another length"));
    }

    #[test]
    fn another_version_than_the_listed_one_is_refused() {
        let signer = Signer::new();
        let table = row("mb3", &mb3());
        for (version, build) in [([0, 9, 5], BUILD), ([0, 9, 4], 0), ([0, 9, 4], BUILD + 1)] {
            let signed = signer.sign(mb3(), 1, version, build);
            assert!(why(&signed, &signer.1, &table).contains("signed as"));
        }
    }

    #[test]
    fn a_file_with_a_path_of_the_build_machine_is_refused() {
        let signer = Signer::new();
        let mut file = mb3();
        let path = b"/Users/somebody/.cargo/registry/src/lib.rs";
        file[0x800..][..path.len()].copy_from_slice(path);
        crc(&mut file);
        let signed = signer.sign(file.clone(), 1, [0, 9, 4], BUILD);
        assert!(why(&signed, &signer.1, &row("mb3", &file)).contains("machine that built it"));
    }

    #[test]
    fn a_model_without_a_run_is_refused() {
        let signer = Signer::new();
        // The 4 has the envelope of the 4 Pro and can be signed as one.
        let mut mb5 = product(slot_image::product::Target::Mb5);
        mb5[40] = 5;
        slot_image::product::Target::Mb5.seal(&mut mb5, 64).unwrap();
        let signed = signer.sign(wrapped(&mb5), 4, [0, 9, 4], BUILD);
        let table = row("vb4", &vb4()) + &row("mb5", &mb5);
        assert!(why(&signed, &signer.1, &table).contains("did not run on a real vb4"));
        let signed = signer.sign(mb3(), 1, [0, 9, 4], BUILD);
        assert!(why(&signed, &signer.1, &table).contains("did not run on a real mb3"));
    }

    #[test]
    fn the_table_has_what_ran() {
        let table = include_str!("../../../docs/UNITS.md");
        for (board, digest) in [
            (
                Board::Mb3,
                "9214b4f354cc4a3c1b15117d3d492ee0b68bed3717159d4232e2ad394856df68",
            ),
            (
                Board::Vb4,
                "d2514ff1e568a6d72bbdb317dc813a4683d6c3caa6609725413a99020ac7ea33",
            ),
        ] {
            let run = ran(table, board, digest).unwrap();
            assert_eq!(
                (run.version.as_str(), run.commit.as_str()),
                ("0.9.4", COMMIT)
            );
            assert!(ran(table, Board::Mb5, digest).is_none());
            assert!(ran(table, board, &digest.replace('4', "5")).is_none());
        }
    }

    #[test]
    fn only_the_key_of_the_releases_will_do() {
        let dir = Scratch::new().unwrap();
        let pem = openssl(&["pkey", "-pubin", "-inform", "DER"], &Signer::new().1).unwrap();
        fs::write(dir.0.join("key.pem"), pem).unwrap();
        let error = release(&[], &dir.0.join("key.pem"), &dir.0.join("out")).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("not the public key of the releases")
        );
        assert!(!dir.0.join("out").exists());
    }
}
