//! Representative device capabilities.
use purifier_ui::{Profile, screens::ModeView::*};

#[test]
fn three_mode_panel_skips_manual_levels() {
    let ui = Profile::new(false, 15);
    assert_eq!(ui.cycle(), &[Sleep, Favorite(0), Auto]);
    assert_eq!(ui.next_mode(Sleep), Favorite(0));
    assert_eq!(ui.next_mode(Favorite(14)), Auto);
    assert_eq!(ui.next_mode(Auto), Sleep);
    assert_eq!(ui.label(Level(1)).as_str(), "--");
}

#[test]
fn favorite_levels_follow_the_selected_speed_table() {
    let short = Profile::new(true, 12);
    assert_eq!(short.label(Favorite(11)).as_str(), "Favorite 11");
    assert_eq!(short.label(Favorite(12)).as_str(), "Favorite");
    assert_eq!(Profile::THREE_H.label(Favorite(14)).as_str(), "Favorite 14");
    for profile in [short, Profile::THREE_H] {
        assert_eq!(profile.next_mode(Sleep), Level(1));
        assert_eq!(profile.next_mode(Level(3)), Favorite(0));
        assert_eq!(profile.next_mode(Favorite(5)), Auto);
    }
}
