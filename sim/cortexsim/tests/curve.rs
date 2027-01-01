//! Auto, Favorite and response to curve parameters stored or sent by the host.
mod harness;

#[path = "curve/curve_settings.rs"]
mod curve_settings;
#[path = "curve/speeds.rs"]
mod speeds;

crate::scenarios! { [mb3] {
    speeds::auto_uses_fresh_samples_then_the_minute_mean,
    speeds::auto_holds_the_motor_inside_the_dead_band,
    speeds::auto_tracks_the_concentration_sequence,
    curve_settings::the_default_curve_is_offered_from_the_start,
    curve_settings::a_curve_write_is_applied_and_reported,
    curve_settings::host_parameters_expire_at_restart,
    curve_settings::the_curve_follows_the_speeds_of_the_unit,
    curve_settings::v17_keeps_individual_speed_writes_until_the_table_is_valid,
    curve_settings::v17_favorite_batch_applies_writes_in_wire_order,
    curve_settings::the_curve_uses_calibrated_speeds_and_common_limits,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    speeds::auto_uses_fresh_samples_then_the_minute_mean,
    curve_settings::a_curve_write_is_applied_and_reported,
    curve_settings::host_parameters_expire_at_restart,
} }

mod favorite {
    crate::scenarios! { [mb5, vb4] {
        speeds::keeps_an_unknown_favorite_word,
        speeds::runs_at_a_favorite_speed,
    } }
}
