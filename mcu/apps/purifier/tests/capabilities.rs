//! Independent, synthetic combinations of capabilities. None is a board selector.
use drv_pms::{Kind, Reading, encode};
use product_inputs::Model::{Mb3, Meb1, Za1};
use purifier::{Appliance, DEFAULTS, product};
use purifier_core::{Mode, Settings};
use purifier_profiles::wire::{MB3, Product};
use purifier_storage::layout::{Layout, Stored};
use purifier_ui::{Profile, panel::ProductPanel};

static SMARTMI_PANEL: Product = Product {
    model: Za1,
    wire: miio_device::profile::MB3,
    ..MB3
};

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
    let run = |settings: Settings, panel_product: &'static Product| {
        let mut unit = Appliance::new(Mb3, Default::default(), 0);
        unit.restore(Some(settings));
        let mut panel = ProductPanel::new(panel_product);
        let ui = panel.ui();
        ui.boot(0);
        assert!(std::ptr::eq(
            ui.profile().art,
            Profile::for_product(product(panel_product.model)).art
        ));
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
        let state = unit.settings();
        let status = panel.status_from_link(10, unit.link_mut(), state, &first.snapshot);
        assert_eq!(status.pm25, Some(20));
        let _frame = panel.snapshot(status);
        let open = unit.control(20, 1, Default::default());
        (target, first.speed, open.speed)
    };
    let initial = run(stored.settings, &SMARTMI_PANEL);
    let same_panel = run(stored.settings, &MB3);
    assert_eq!(initial, same_panel);
    let independent = run(
        Settings {
            power: true,
            ..DEFAULTS
        },
        &SMARTMI_PANEL,
    );
    assert_eq!(initial, independent);
    let mut saved = stored;
    saved.settings.brightness = 1;
    assert!(saved.update(Meb1, &mut image, &stored));
    let restored = Stored::decode(Meb1, &image, Stored::from_settings(DEFAULTS)).unwrap();
    assert_eq!(restored.settings, saved.settings);
    assert_eq!(run(restored.settings, &SMARTMI_PANEL), initial);
}
