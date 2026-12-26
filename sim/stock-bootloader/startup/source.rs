//! Keep paths and image bytes local. Verify the bytes actually sent to CortexSim.
use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};

pub struct Source {
    pub image: Vec<u8>,
    pub pin: Option<Pin>,
    prefix: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pin {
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
                profile,
                revision: field("REVISION"),
                region: field("REGION"),
                version,
                digest,
            }
        });
        Self { image, pin, prefix }
    }

    pub fn candidate(&self) -> Result<Vec<u8>, &'static str> {
        file(&format!("{}_ELF", self.prefix))
    }
}
