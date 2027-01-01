//! Select enclosure illustrations from each enabled product declaration.

use std::env;

use purifier_profiles::{Model, catalogue::Artwork};

fn main() {
    let embedded = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("arm");
    let selected = |model: Model| {
        env::var_os(format!("CARGO_FEATURE_{}", model.id().to_ascii_uppercase())).is_some()
    };
    let restricted = embedded && Model::ALL.into_iter().any(selected);

    for artwork in [
        Artwork::ThreeH,
        Artwork::Elite,
        Artwork::Four,
        Artwork::FourPro,
        Artwork::Smartmi,
    ] {
        println!("cargo:rustc-check-cfg=cfg(artwork, values(\"{artwork:?}\"))");
        if !restricted {
            println!("cargo:rustc-cfg=artwork=\"{artwork:?}\"");
        }
    }
    if restricted {
        for model in Model::ALL.into_iter().filter(|model| selected(*model)) {
            let artwork = model.panel().artwork;
            println!("cargo:rustc-cfg=artwork=\"{artwork:?}\"");
        }
    }
}
