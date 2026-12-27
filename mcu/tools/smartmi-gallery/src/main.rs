//! Generate the Smartmi documentation from synthetic application sessions.
//! Run `cargo run --locked -p smartmi-gallery` from the MCU workspace.

mod sessions;
mod view;

use std::io;
use std::path::{Path, PathBuf};

fn images() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/images/smartmi-f0")
}

fn main() -> io::Result<()> {
    let output = images();
    std::fs::create_dir_all(&output)?;
    for (name, screen) in sessions::gallery() {
        std::fs::write(output.join(format!("{name}.svg")), screen.svg())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn published_views_match_the_application_sessions() {
        let mut names = BTreeSet::new();
        for (name, screen) in sessions::gallery() {
            assert!(names.insert(name), "duplicate frame {name}");
            let path = images().join(format!("{name}.svg"));
            let published = std::fs::read_to_string(&path).unwrap();
            assert!(published == screen.svg(), "regenerate {}", path.display());
        }
    }
}
