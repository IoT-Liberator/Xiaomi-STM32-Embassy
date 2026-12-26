//! Check the keys, modes and pictures available on each panel.
#![allow(clippy::unwrap_used, missing_docs)]
use purifier_ui::{
    Profile, art,
    screens::{BarKind, ModeView::*},
};

#[test]
fn a_unit_without_manual_speeds_skips_the_levels() {
    let ui = Profile::new(false, BarKind::Tvoc, &art::SMARTMI);
    assert_eq!(ui.cycle(), [Sleep, Favorite(0), Auto]);
    assert_eq!(ui.next_mode(Sleep), Favorite(0));
    assert_eq!(ui.next_mode(Favorite(9)), Auto);
    assert_eq!(ui.next_mode(Auto), Sleep);
    let four = Profile::new(true, BarKind::Pm10, &art::FOUR_PRO);
    for profile in [four, Profile::THREE_H] {
        assert_eq!(profile.next_mode(Sleep), Level(1));
        assert_eq!(profile.next_mode(Level(3)), Favorite(0));
        assert_eq!(profile.next_mode(Auto), Sleep);
    }
}

#[test]
fn each_model_has_the_pictures_of_its_openings_and_functions() {
    for (art, door, cover, ion, plasma) in [
        (&art::THREE_H, true, false, false, false),
        (&art::FOUR, true, true, true, false),
        (&art::FOUR_PRO, true, true, true, false),
        (&art::ELITE, false, true, false, true),
        (&art::SMARTMI, true, false, false, false),
    ] {
        assert_eq!((art.door.is_some(), art.cover.is_some()), (door, cover));
        assert_eq!((art.ion.is_some(), art.plasma.is_some()), (ion, plasma));
        assert_eq!(art.uv.is_some(), plasma);
    }
}
