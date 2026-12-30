//! Independent, synthetic combinations of capabilities. None is a board selector.
use drv_pms::{Kind, Reading, encode};
use product_inputs::Model::{Mb3, Meb1, Za1};
use purifier::{Appliance, DEFAULTS, product};
use purifier_core::{Mode, Settings};
use purifier_storage::layout::{Layout, Stored};
use purifier_ui::{Profile, Ui};

#[test]
fn the_storage_map_and_panel_art_cannot_replace_the_drive_or_particle_parser() {
    // Use Elite EEPROM bytes, the 3H controller and motor, Smartmi artwork,
    // and the direct H44 coarse word observed by the 4 Pro protocol.
    let mut image = vec![0xff; Layout::new(Meb1).read_len()];
    image[0..4].copy_from_slice(&[1, 0, 3, 2]);
    let stored = Stored::decode(Meb1, &image, Stored::from_settings(DEFAULTS)).unwrap();
    assert!(stored.settings.power);
    assert_eq!(stored.settings.favorite_level, 3);
    assert_eq!(stored.settings.mode, Mode::Auto);
    let mut words = [0; 13];
    words[..4].copy_from_slice(&[0, 20, 80, 39]);
    let frame = encode(Reading::from_words(Kind::H44, words));
    let run = |settings: Settings, art| {
        let mut unit = Appliance::new(Mb3, Default::default(), 0);
        unit.restore(Some(settings));
        let profile = Profile::new(product(Mb3).speeds.manual_rpm.is_some(), art);
        let mut ui = Ui::with_profile(profile);
        ui.boot(0);
        assert!(std::ptr::eq(ui.profile().art, art));
        assert_eq!(
            ui.profile().cycle(),
            Profile::for_product(product(Mb3)).cycle()
        );
        unit.particle_batch(10, &frame);
        let first = unit.control(10, 0, Default::default());
        let target = first.snapshot.curve.unwrap().record.running;
        assert_eq!(first.local_air.pm25, Some(20));
        assert_eq!(first.local_air.coarse, Some(39));
        assert_eq!(target.1, 1721);
        assert_eq!(target.2, 390);
        let open = unit.control(20, 1, Default::default());
        (target, first.speed, open.speed)
    };
    let initial = run(stored.settings, Profile::for_product(product(Za1)).art);
    let same_panel = run(stored.settings, Profile::for_product(product(Mb3)).art);
    assert_eq!(initial, same_panel);
    let independent = run(
        Settings {
            power: true,
            ..DEFAULTS
        },
        Profile::for_product(product(Za1)).art,
    );
    assert_eq!(initial, independent);
}
