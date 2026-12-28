//! All reference images use the production control selection and renderer.
//! The samples are synthetic. Each scene is projected at the gallery clock.
use crate::binding::{IKEA, PURIFIER, T, observation, snapshot, sources, sources_at};
use crate::{ELITE, FOUR_PRO, MB3, Profile, Scenes, Shown, base};
use external_air::Show;
use purifier_ui::panel::Presentation;

pub(crate) fn frames(v: &mut Scenes) {
    let mut air = sources();
    let mut deck = Presentation::default();
    let mut sample = |name, status| v.on(name, Profile::THREE_H, status, Shown::None);

    snapshot(&MB3, &mut air, &mut deck, T - 400, base());
    let bound = snapshot(&MB3, &mut air, &mut deck, T, base());
    sample("binding_coarse", bound);
    for (name, show) in [
        ("binding_compare_pm25", Show::All),
        ("binding_details_four_pro", Show::One(PURIFIER)),
        ("binding_details_alpstuga", Show::One(IKEA)),
    ] {
        air.pending_show = Some(show);
        sample(name, snapshot(&MB3, &mut air, &mut deck, T, base()));
    }
    let mut air = sources_at(T - 3000);
    let mut deck = Presentation::default();
    snapshot(&MB3, &mut air, &mut deck, T - 3000, base());
    sample(
        "binding_climate",
        snapshot(&MB3, &mut air, &mut deck, T, base()),
    );

    // A separate example uses a synthetic six-channel room monitor.
    let mut air = sources_at(T - 9000);
    let mut deck = Presentation::default();
    air.register(PURIFIER, "Test monitor", 0x3f).unwrap();
    air.observe(
        T - 9000,
        observation(
            PURIFIER,
            2,
            [Some(20), Some(6), Some(80), Some(125), Some(215), Some(500)],
        ),
    )
    .unwrap();
    for (start, name) in [
        (T - 3000, "binding_compare_tvoc"),
        (T - 6000, "binding_compare_pm10"),
        (T - 9000, "binding_compare_pm1"),
    ] {
        let mut pass = Presentation::default();
        air.pending_show = Some(Show::All);
        snapshot(&MB3, &mut air, &mut pass, start, base());
        sample(name, snapshot(&MB3, &mut air, &mut pass, T, base()));
    }
    air.pending_show = Some(Show::One(PURIFIER));
    sample(
        "binding_six_channels",
        snapshot(&MB3, &mut air, &mut deck, T, base()),
    );

    let mut air = sources();
    let mut deck = Presentation::default();
    assert!(air.remove(PURIFIER));
    snapshot(&MB3, &mut air, &mut deck, T - 400, base());
    sample(
        "binding_alpstuga",
        snapshot(&MB3, &mut air, &mut deck, T, base()),
    );
    air.observe(
        T,
        observation(IKEA, 2, [Some(1234), None, None, None, None, None]),
    )
    .unwrap();
    sample(
        "binding_four_digits",
        snapshot(&MB3, &mut air, &mut deck, T, base()),
    );
    let mut air = sources_at(T - 1000);
    let mut deck = Presentation::default();
    snapshot(&MB3, &mut air, &mut deck, T - 1000, base());
    air.clear_external();
    snapshot(&MB3, &mut air, &mut deck, T - 400, base());
    sample(
        "binding_local",
        snapshot(&MB3, &mut air, &mut deck, T, base()),
    );

    let mut treated = bound;
    treated.functions.uv = true;
    treated.functions.plasma = true;
    v.on("binding_plasma_uv", ELITE, treated, Shown::None);
    let mut ionized = bound;
    ionized.functions.ionizer = true;
    v.on("binding_ionizer", FOUR_PRO, ionized, Shown::None);
}
