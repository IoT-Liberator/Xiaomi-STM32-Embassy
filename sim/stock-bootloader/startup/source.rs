//! Keep paths and image bytes local. Verify the bytes actually sent to CortexSim.
use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};

pub struct Source {
    pub image: Vec<u8>,
    pub pin: Option<Pin>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pin {
    pub network: &'static str,
    pub profile: &'static str,
    pub revision: String,
    pub region: String,
    pub version: String,
    pub digest: String,
}

fn sha256(bytes: &[u8]) -> String {
    let mut child = Command::new("openssl")
        .args(["dgst", "-sha256", "-binary"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("openssl");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(bytes)
        .expect("hash input");
    let output = child.wait_with_output().expect("SHA256");
    assert!(
        output.status.success() && output.stdout.len() == 32,
        "SHA256"
    );
    output.stdout.iter().map(|b| format!("{b:02x}")).collect()
}

fn file(key: &str) -> Result<Vec<u8>, &'static str> {
    let path = env::var_os(key).ok_or("missing image variable")?;
    std::fs::read(path).map_err(|_| "cannot read input")
}

impl Source {
    pub fn load(profile: &'static str) -> Self {
        let prefix = format!("PEMU_{}", profile.to_ascii_uppercase());
        let image =
            file(&format!("{prefix}_STOCK")).unwrap_or_else(|_| panic!("provide {prefix}_STOCK"));
        let field = |name| {
            let key = format!("{prefix}_{name}");
            let value = env::var(&key).unwrap_or_else(|_| panic!("provide {key}"));
            assert!(
                !value.is_empty()
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
                "invalid {key}"
            );
            value
        };
        let pin = env::var_os("PEMU_COMPARE").map(|mode| {
            assert!(mode == "1", "expected PEMU_COMPARE=1");
            let digest = sha256(&image);
            assert!(field("SHA256") == digest, "OEM input SHA256 mismatch");
            let version = field("VERSION");
            assert!(
                version.len() == 4 && version.bytes().all(|b| b.is_ascii_digit()),
                "expected four version digits"
            );
            Pin {
                network: "offline",
                profile,
                revision: field("REVISION"),
                region: field("REGION"),
                version,
                digest,
            }
        });
        Self { image, pin }
    }

    pub fn candidate(profile: &str) -> Result<Vec<u8>, &'static str> {
        let prefix = format!("PEMU_{}", profile.to_ascii_uppercase());
        if firmware_scenarios::segmented_model(profile).is_some() {
            return file(&format!("{}_ELF", prefix));
        }
        let pack = file(&format!("{}_PACK", prefix))?;
        let model: purifier_models::Model = profile.parse().map_err(|_| "unknown image profile")?;
        model
            .verify(&pack)
            .map_err(|_| "invalid candidate transfer")?;
        Ok(pack)
    }
}

/// A missing row would silently remove a board from the private comparison.
pub fn check_inventory(profiles: &[&str]) {
    let mut remaining = profiles.to_vec();
    for row in include_str!("../../comparison/purifiers.txt").lines() {
        let mut fields = row.split_whitespace();
        let Some(profile) = fields.next() else {
            continue;
        };
        if profile == "#" {
            continue;
        }
        let index = remaining
            .iter()
            .position(|&id| id == profile)
            .expect("duplicate or unknown comparison profile");
        remaining.swap_remove(index);
        let [_, _, version, digest]: [&str; 4] = fields
            .collect::<Vec<_>>()
            .try_into()
            .expect("expected revision, region, version and SHA-256");
        assert!(version.len() == 4 && version.bytes().all(|b| b.is_ascii_digit()));
        assert!(
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
    }
    assert!(
        remaining.is_empty(),
        "missing comparison pins for {remaining:?}"
    );
}

pub fn pinned_version(id: &str) -> &'static str {
    include_str!("../../comparison/purifiers.txt")
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            (fields.next()? == id).then(|| fields.nth(2)).flatten()
        })
        .next()
        .expect("missing profile version")
}
