//! Select enclosure illustrations from each enabled product declaration.

#[path = "../../products/purifier/selection.rs"]
mod selection;

use purifier_profiles::{Target, catalogue::Artwork};

fn main() {
    let selected = selection::select().map(|id| {
        use purifier_profiles::catalogue::Ui;
        match Target::selected(id)
            .expect("registered product")
            .product()
            .ui
        {
            Ui::Oled(artwork) => Some(artwork),
            Ui::None | Ui::Segmented { .. } => None,
        }
    });

    for artwork in [
        Artwork::ThreeH,
        Artwork::Elite,
        Artwork::Four,
        Artwork::FourPro,
        Artwork::Smartmi,
    ] {
        println!("cargo:rustc-check-cfg=cfg(artwork, values(\"{artwork:?}\"))");
        if selected.is_none_or(|active| active == Some(artwork)) {
            println!("cargo:rustc-cfg=artwork=\"{artwork:?}\"");
        }
    }
}
