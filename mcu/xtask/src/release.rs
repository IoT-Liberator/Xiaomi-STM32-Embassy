//! What a release carries: the signed copies of files that ran on a unit, the public
//! key and the checksums. An updater on the ESP32 takes nothing else.
use crate::{
    board::BufferedModel,
    signature::{hex, public_key, sha256},
};
use anyhow::{Context, Result, bail, ensure};
use purifier_profiles::Model;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// SHA-256 of the DER form of the public key that releases are signed for.
const KEY: &str = "c7aa9dd6aa8951b520307c19a02a3c88834f4e42988aeafef1a04c260e715487";
/// A row of the table of unit runs.
struct Run {
    version: String,
    commit: String,
}

fn ran(table: &str, board: BufferedModel, digest: &str) -> Option<Run> {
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

/// Unit evidence applies to one exact program, version and build.
fn check(signed: &[u8], key: &[u8], table: &str) -> Result<String> {
    let package = crate::package::authenticate(signed, key)?;
    let board = package.board;
    ensure!(
        matches!(board.model(), Model::Mb3 | Model::Vb4),
        "no release qualification for {}",
        board.id()
    );
    crate::pack::refuse_source_paths(package.native)?;
    let digest = package.bench_digest()?;
    let Some(run) = ran(table, board, &digest) else {
        bail!(
            "{digest} did not run on a real {}: docs/validation/units.md has no such file",
            board.id()
        );
    };
    let [major, minor, patch] = package.version;
    let version = format!("{major}.{minor}.{patch}");
    let build = format!("{:08x}", package.build);
    ensure!(
        version == run.version && run.commit.starts_with(&build),
        "signed as {version}+{build}, docs/validation/units.md has {} of {}",
        run.version,
        run.commit
    );
    ensure!(
        package.format == if package.version >= [0, 9, 5] { 2 } else { 1 },
        "wrong distribution channel for {version}"
    );
    Ok(format!("{}.signed.bin", board.id()))
}

/// Fill the empty directory `out` with what a release carries. Nothing is written before
/// every file has passed.
pub fn release(files: &[PathBuf], key: &Path, out: &Path) -> Result<()> {
    let table = fs::read_to_string(crate::cargo::root()?.join("../docs/validation/units.md"))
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
    use crate::package::{BLOCK, CONTENT};
    use crate::signature::{P256, Scratch, openssl};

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
        fn sign(&self, image: Vec<u8>, kind: u8, version: [u16; 3], build: u32) -> Vec<u8> {
            self.distribution(1, image, kind, version, build)
        }
        fn distribution(
            &self,
            format: u16,
            mut image: Vec<u8>,
            kind: u8,
            version: [u16; 3],
            build: u32,
        ) -> Vec<u8> {
            let len = u32::try_from(image.len()).unwrap();
            image[4..8].copy_from_slice(&len.to_le_bytes());
            let mut m = b"MSIG".to_vec();
            m.extend(format.to_le_bytes());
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
        const SLOT: purifier_profiles::Target =
            purifier_profiles::Target::Buffered(Model::Mb3.expect_buffered());
        const APP_BASE: u32 = SLOT.memory().program.start;
        let mut code = [0; 64];
        code[..4].copy_from_slice(&0x2004_0000_u32.to_le_bytes());
        code[4..8].copy_from_slice(&(APP_BASE + 9).to_le_bytes());
        crate::purifier::native_image(SLOT, &[(APP_BASE, &code)]).unwrap()
    }
    fn product(target: purifier_profiles::BufferedModel) -> Vec<u8> {
        let mut file = vec![0; target.transfer_len(64).unwrap()];
        let vectors = &mut file[target.vector_offset()..];
        vectors[..4].copy_from_slice(&0x2000_c000_u32.to_le_bytes());
        vectors[4..8].copy_from_slice(&(target.base() + 9).to_le_bytes());
        target.seal(&mut file, 64).unwrap();
        file
    }
    fn vb4() -> Vec<u8> {
        product(Model::Vb4.expect_buffered())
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
    fn distribution_metadata_never_reaches_a_native_slot() {
        let signer = Signer::new();
        let image = mb3();
        let table = row("mb3", &image).replace("0.9.4", "0.9.5");
        let v2 = signer.distribution(2, wrapped(&image), 1, [0, 9, 5], BUILD);
        let package = crate::package::authenticate(&v2, &signer.1).unwrap();
        assert_eq!(package.native, image);
        assert!(package.native[8..512].iter().all(|&b| b == 0xff));
        assert_eq!(check(&v2, &signer.1, &table).unwrap(), "mb3.signed.bin");
        let v1 = signer.sign(image.clone(), 1, [0, 9, 4], BUILD);
        let installed = crate::package::authenticate(&v1, &signer.1).unwrap();
        assert_eq!(installed.native, v1);
        assert_eq!(
            installed.bench_digest().unwrap(),
            package.bench_digest().unwrap()
        );
        for wrapped_slot in [v1, {
            let mut reserved = image.clone();
            reserved[511] = 0;
            crc(&mut reserved);
            reserved
        }] {
            let nested = signer.distribution(2, wrapped(&wrapped_slot), 1, [0, 9, 5], BUILD);
            assert!(why(&nested, &signer.1, &table).contains("non-native slot header"));
        }
        let wrong_channel = signer.sign(image.clone(), 1, [0, 9, 5], BUILD);
        assert!(why(&wrong_channel, &signer.1, &table).contains("wrong distribution channel"));
        let unknown = signer.distribution(3, wrapped(&image), 1, [0, 9, 5], BUILD);
        assert!(why(&unknown, &signer.1, &table).contains("unsupported MSIG"));
        let mut bad_crc = image;
        bad_crc[0] ^= 1;
        let signed = signer.distribution(2, wrapped(&bad_crc), 1, [0, 9, 5], BUILD);
        assert!(why(&signed, &signer.1, &table).contains("invalid native image"));
    }

    #[test]
    fn conflicting_product_markers_are_rejected_after_authentication() {
        let signer = Signer::new();
        let mut image = vb4();
        let marks = b"vb4 stock-loader mb5 stock-loader";
        image[8..8 + marks.len()].copy_from_slice(marks);
        Model::Vb4.expect_buffered().seal(&mut image, 64).unwrap();
        let data = signer.distribution(2, wrapped(&image), 4, [0, 9, 5], BUILD);
        assert!(crate::package::authenticate(&data, &signer.1).is_err());
    }

    #[test]
    fn equal_slot_geometry_does_not_make_two_products_interchangeable() {
        let signer = Signer::new();
        for (board, kind) in [
            (Model::Meb1.expect_buffered(), 2),
            (Model::Mb5.expect_buffered(), 3),
            (Model::Vb4.expect_buffered(), 4),
            (Model::Za1.expect_buffered(), 5),
        ] {
            let mut image = product(board);
            let pos = board.vector_offset() + 8;
            let marker = format!("{} stock-loader", board.id());
            image[pos..pos + marker.len()].copy_from_slice(marker.as_bytes());
            board.seal(&mut image, 64).unwrap();
            let signed = signer.distribution(2, wrapped(&image), kind, [0, 9, 5], BUILD);
            let authenticated = crate::package::authenticate(&signed, &signer.1).unwrap();
            assert_eq!(authenticated.native, image);
            assert_eq!(authenticated.board, board);
            if kind == 3 || kind == 4 {
                let other = signer.distribution(2, wrapped(&image), 7 - kind, [0, 9, 5], BUILD);
                assert!(why(&other, &signer.1, "").contains("wrong product marker"));
            }
        }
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
        let mut mb5 = product(Model::Mb5.expect_buffered());
        mb5[40] = 5;
        Model::Mb5.expect_buffered().seal(&mut mb5, 64).unwrap();
        let signed = signer.sign(wrapped(&mb5), 4, [0, 9, 4], BUILD);
        let table = row("vb4", &vb4()) + &row("mb5", &mb5);
        assert!(why(&signed, &signer.1, &table).contains("did not run on a real vb4"));
        let signed = signer.sign(mb3(), 1, [0, 9, 4], BUILD);
        assert!(why(&signed, &signer.1, &table).contains("did not run on a real mb3"));
    }

    #[test]
    fn the_table_has_what_ran() {
        let table = include_str!("../../../docs/validation/units.md");
        for (board, digest) in [
            (
                Model::Mb3.expect_buffered(),
                "9214b4f354cc4a3c1b15117d3d492ee0b68bed3717159d4232e2ad394856df68",
            ),
            (
                Model::Vb4.expect_buffered(),
                "d2514ff1e568a6d72bbdb317dc813a4683d6c3caa6609725413a99020ac7ea33",
            ),
        ] {
            let run = ran(table, board, digest).unwrap();
            assert_eq!(
                (run.version.as_str(), run.commit.as_str()),
                ("0.9.4", COMMIT)
            );
            assert!(ran(table, Model::Mb5.expect_buffered(), digest).is_none());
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
