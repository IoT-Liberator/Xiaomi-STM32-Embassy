//! Check the keys, modes and pictures available on each panel.
#![allow(clippy::unwrap_used, missing_docs)]
const MB3: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb3.expect_buffered());
const MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
const MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
const VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
const ZA1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Za1.expect_buffered());
use purifier_profiles::Model;
use purifier_ui::{Profile, screens::ModeView::*};

#[test]
fn a_unit_without_manual_speeds_skips_the_levels() {
    let ui = Profile::for_product(&ZA1);
    assert_eq!(ui.cycle(), [Sleep, Favorite(0), Auto]);
    assert_eq!(ui.next_mode(Sleep), Favorite(0));
    assert_eq!(ui.next_mode(Favorite(9)), Auto);
    assert_eq!(ui.next_mode(Auto), Sleep);
    for product in [&MB3, &MEB1, &MB5, &VB4] {
        let profile = Profile::for_product(product);
        assert_eq!(profile.next_mode(Sleep), Level(1));
        assert_eq!(profile.next_mode(Level(3)), Favorite(0));
        assert_eq!(profile.next_mode(Auto), Sleep);
    }
}

#[test]
fn each_model_has_the_pictures_of_its_openings_and_functions() {
    for (product, door, cover, ion, plasma) in [
        (&MB3, true, false, false, false),
        (&MB5, true, true, true, false),
        (&VB4, true, true, true, false),
        (&MEB1, false, true, false, true),
        (&ZA1, true, false, false, false),
    ] {
        let art = Profile::for_product(product).art;
        assert_eq!((art.door.is_some(), art.cover.is_some()), (door, cover));
        assert_eq!((art.ion.is_some(), art.plasma.is_some()), (ion, plasma));
        assert_eq!(art.uv.is_some(), plasma);
    }
}
