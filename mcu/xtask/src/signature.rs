//! SHA-256 and the P-256 signature of a release, with the openssl of the system. `release`
//! checks signed files with it. Nothing here reads a private key.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// DER of a P-256 public key up to its point (RFC 5480).
pub const P256: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];
/// Run openssl and give it `input`. Nothing here reads a private key.
pub fn openssl(args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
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

pub fn sha256(data: &[u8]) -> Result<[u8; 32]> {
    let out = openssl(&["dgst", "-sha256", "-binary"], data)?;
    out.try_into()
        .map_err(|_| anyhow::anyhow!("no SHA-256 from openssl"))
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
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

/// The ECDSA signature. openssl takes key and signature from files only.
pub fn verify(message: &[u8], rs: &[u8], key: &[u8]) -> Result<()> {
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
pub struct Scratch(pub PathBuf);
impl Scratch {
    pub fn new() -> Result<Self> {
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

pub fn public_key(pem: &[u8]) -> Result<Vec<u8>> {
    let der = openssl(&["pkey", "-pubin", "-outform", "DER"], pem).context("not a public key")?;
    ensure!(
        der.starts_with(&P256) && der.len() == P256.len() + 65,
        "not a P-256 key"
    );
    Ok(der)
}
