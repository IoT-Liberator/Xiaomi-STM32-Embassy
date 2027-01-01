//! Independent, synthetic combinations of capabilities. None is a board selector.
use drv_pms::{Kind, Reading, encode};
const MB3: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb3.expect_buffered();
const MEB1: purifier_profiles::BufferedModel = purifier_profiles::Model::Meb1.expect_buffered();
const ZA1: purifier_profiles::BufferedModel = purifier_profiles::Model::Za1.expect_buffered();
use purifier::{Appliance, DEFAULTS, product};
use purifier_core::{Mode, Settings};
use purifier_profiles::wire::Product;
use purifier_storage::layout::{Layout, Stored};
use purifier_ui::{Profile, art, panel::ProductPanel};

const fn panel_with_keys(model: product_inputs::BufferedModel) -> Product {
    Product {
        panel: model.panel(),
        ..*product(MB3)
    }
}

static SMARTMI_PANEL: Product = panel_with_keys(ZA1);

#[test]
fn the_storage_map_and_panel_art_cannot_replace_the_drive_or_particle_parser() {
    // Use Elite EEPROM bytes, the 3H controller and motor, Smartmi artwork,
    // and the direct H44 coarse word observed by the 4 Pro protocol.
    let mut image = vec![0xff; Layout::for_model(MEB1.model()).unwrap().read_len()];
    image[0..4].copy_from_slice(&[1, 0, 3, 2]);
    let stored = Stored::decode(MEB1, &image, Stored::from_settings(DEFAULTS)).unwrap();
    assert!(stored.settings.power);
    assert_eq!(stored.settings.favorite_level, 3);
    assert_eq!(stored.settings.mode, Mode::Auto);
    let mut words = [0; 13];
    words[..4].copy_from_slice(&[0, 20, 80, 39]);
    let frame = encode(Reading::from_words(Kind::H44, words));
    let run = |settings: Settings, panel_product: &'static Product, expected_art: &art::Art| {
        let mut unit = Appliance::new(MB3, Default::default(), 0);
        unit.restore(Some(settings));
        let mut panel = ProductPanel::new(panel_product);
        let ui = panel.ui();
        ui.boot(0);
        assert!(std::ptr::eq(ui.profile().art, expected_art));
        assert_eq!(
            ui.profile().cycle(),
            Profile::for_product(product(MB3)).cycle()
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
    let initial = run(stored.settings, &SMARTMI_PANEL, &art::SMARTMI);
    let same_panel = run(stored.settings, product(MB3), &art::THREE_H);
    assert_eq!(initial, same_panel);
    let independent = run(
        Settings {
            power: true,
            ..DEFAULTS
        },
        &SMARTMI_PANEL,
        &art::SMARTMI,
    );
    assert_eq!(initial, independent);
    let mut saved = stored;
    saved.settings.brightness = 1;
    assert!(saved.update(MEB1, &mut image, &stored));
    let restored = Stored::decode(MEB1, &image, Stored::from_settings(DEFAULTS)).unwrap();
    assert_eq!(restored.settings, saved.settings);
    assert_eq!(
        run(restored.settings, &SMARTMI_PANEL, &art::SMARTMI),
        initial
    );
}

#[test]
fn treatment_follows_the_controller_when_only_the_panel_changes() {
    const MB5: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb5.expect_buffered();
    const VB4: purifier_profiles::BufferedModel = purifier_profiles::Model::Vb4.expect_buffered();
    static ELITE_PANEL: Product = panel_with_keys(MEB1);
    static FOUR_PANEL: Product = panel_with_keys(MB5);
    static PRO_PANEL: Product = panel_with_keys(VB4);
    for (model, ionizer, plasma, uv) in [
        (MEB1, false, true, true),
        (MB5, true, false, false),
        (VB4, true, false, false),
        (ZA1, false, false, false),
        (MB3, false, false, false),
    ] {
        let initial = Appliance::new(model, Default::default(), 0);
        let state = &initial.link().model_state;
        assert_eq!(
            (state.ionizer, state.plasma.on, state.uv),
            (ionizer, plasma, uv)
        );
        for board in [
            product(MB3),
            &SMARTMI_PANEL,
            &ELITE_PANEL,
            &FOUR_PANEL,
            &PRO_PANEL,
        ] {
            let mut panel = ProductPanel::new(board);
            // Unsupported flags must stay invisible, even with synthetic stale settings.
            for (ion_on, plasma_on, uv_on, mode, in_sleep) in [
                (true, true, true, Mode::Auto, false),
                (true, true, true, Mode::Sleep, false),
                (true, true, true, Mode::Sleep, true),
                (true, false, false, Mode::Auto, false),
                (false, true, false, Mode::Auto, false),
                (false, false, true, Mode::Auto, false),
                (false, false, false, Mode::Auto, false),
            ] {
                let mut unit = Appliance::new(model, Default::default(), 0);
                unit.restore(Some(Settings {
                    power: true,
                    mode,
                    ..DEFAULTS
                }));
                unit.particle_batch(10, &encode(Reading::new(Kind::H42, 40)));
                let link = unit.link_mut();
                link.model_state.ionizer = ion_on;
                link.model_state.uv = uv_on;
                link.model_state.plasma.on = plasma_on;
                link.model_state.plasma.in_sleep = in_sleep;
                let pass = unit.control(10, 0, Default::default());
                assert!(pass.speed.is_some());
                let settings = unit.settings();
                let status = panel.status_from_link(10, unit.link_mut(), settings, &pass.snapshot);
                let f = status.functions;
                assert_eq!(
                    (pass.outputs.ionizer, pass.outputs.uv),
                    (f.ionizer || f.plasma, f.uv),
                    "drive for {model:?}, panel {:?}, {mode:?}",
                    board.panel
                );
                let stopped = unit.control(12, 1, Default::default());
                assert!(!stopped.outputs.ionizer && !stopped.outputs.uv);
                assert_eq!(
                    (f.ionizer, f.plasma, f.uv),
                    (
                        ionizer && ion_on,
                        plasma && plasma_on && (mode != Mode::Sleep || in_sleep),
                        uv && uv_on
                    ),
                    "controller {model:?}, panel {:?}, {mode:?}",
                    board.panel,
                );
            }
        }
    }
}
