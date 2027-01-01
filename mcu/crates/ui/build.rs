//! Select enclosure illustrations from each enabled product declaration.

#[path = "../../products/purifier/selection.rs"]
mod selection;

use purifier_profiles::{Target, catalogue::Artwork};

fn main() {
    let selected = selection::select().map(|id| {
        Target::selected(id)
            .expect("registered product")
            .product()
            .panel()
            .artwork
    });

    for artwork in [
        Artwork::ThreeH,
        Artwork::Elite,
        Artwork::Four,
        Artwork::FourPro,
        Artwork::Smartmi,
    ] {
        println!("cargo:rustc-check-cfg=cfg(artwork, values(\"{artwork:?}\"))");
        if selected.is_none_or(|active| active == artwork) {
            println!("cargo:rustc-cfg=artwork=\"{artwork:?}\"");
        }
    }
}
