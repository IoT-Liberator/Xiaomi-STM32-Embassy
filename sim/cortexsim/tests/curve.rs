//! Auto, Favorite and response to curve parameters stored or sent by the host.
mod harness;

#[path = "curve/curve_settings.rs"]
mod curve_settings;
#[path = "curve/speeds.rs"]
mod speeds;

crate::scenarios! { [mb3] {
    curve_settings::the_curve_is_offered_from_the_start_and_waits_for_its_parameters,
    curve_settings::a_curve_write_is_applied_and_reported,
    curve_settings::the_first_write_puts_the_curve_in_use_until_a_restart,
    curve_settings::the_curve_follows_the_speeds_of_the_unit,
    curve_settings::auto_steps_are_those_of_the_original,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    speeds::auto_steps_are_those_of_the_original,
    curve_settings::a_curve_write_is_applied_and_reported,
    curve_settings::the_first_write_puts_the_curve_in_use_until_a_restart,
} }

mod favorite {
    crate::scenarios! { [mb5, vb4] {
        speeds::keeps_an_unknown_favorite_word,
        speeds::runs_at_a_favorite_speed,
    } }
}
