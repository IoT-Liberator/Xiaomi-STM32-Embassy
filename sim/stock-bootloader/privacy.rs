//! Compare selected sources to a private fixture without printing any
//! captured bytes. A match reports only the file and byte offset.
use super::image::{capture, root};
use std::collections::HashSet;
use std::process::Command;

fn hex_runs(data: &[u8], image: &[u8], file: &str) {
    let mut i = 0;
    while i + 1 < data.len() {
        if i != 0 && data[i - 1].is_ascii_hexdigit() {
            i += 1;
            continue;
        }
        let start = i;
        let mut bytes = Vec::new();
        while i + 1 < data.len()
            && data[i..i + 2].iter().all(u8::is_ascii_hexdigit)
            && !data.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            bytes.push(
                u8::from_str_radix(std::str::from_utf8(&data[i..i + 2]).unwrap(), 16).unwrap(),
            );
            i += 2;
            let separator = i;
            while i < data.len() && (data[i].is_ascii_whitespace() || b",;:".contains(&data[i])) {
                i += 1
            }
            if separator == i {
                break;
            }
        }
        if bytes.len() >= 6 {
            assert!(
                !image.windows(bytes.len()).any(|w| w == bytes),
                "{file}:{start}"
            );
        }
        i = i.max(start + 1);
    }
}
#[test]
#[ignore = "requires a local 3H flash capture"]
fn private_material_is_absent() {
    let image = capture();
    let windows: HashSet<_> = image
        .windows(12)
        .filter(|w| {
            let first = w[0];
            w.iter()
                .find(|&&b| b != first)
                .is_some_and(|second| w.iter().any(|b| *b != first && b != second))
        })
        .collect();
    let listing = Command::new("git")
        .current_dir(root())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "core.excludesfile=/dev/null",
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            "sim/stock-bootloader",
            "sim/standin",
            "docs/firmware/bootloaders.md",
            "docs/simulation/paired-controllers.md",
        ])
        .output()
        .unwrap();
    assert!(listing.status.success());
    let mut hits = Vec::new();
    for name in listing.stdout.split(|&v| v == 0).filter(|s| !s.is_empty()) {
        let file = std::str::from_utf8(name).unwrap();
        let path = root().join(file);
        if !path.is_file() {
            continue;
        }
        let data = std::fs::read(path).unwrap();
        for (i, word) in data.windows(12).enumerate() {
            if windows.contains(word) {
                hits.push((file, i))
            }
        }
        if std::str::from_utf8(&data).is_ok() {
            hex_runs(&data, image, file)
        }
    }
    assert!(hits.is_empty(), "file names and offsets: {hits:?}");
}
