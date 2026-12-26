//! Filter wear, authenticated usage and limits with no readable tag.
mod harness;

#[path = "filter/filter_tag.rs"]
mod filter_tag;
#[path = "filter/wear.rs"]
mod wear;

crate::scenarios! { [mb3] {
    wear::stored_filter_values_are_reported,
    wear::heavy_air_wears_at_twice_the_rate,
    wear::medium_air_wears_at_one_and_a_half_times_the_rate,
    wear::clean_air_wears_at_the_base_rate,
    wear::a_stopped_fan_does_not_wear_the_filter,
    wear::an_unrecognised_eeprom_gives_no_filter_values,
    wear::an_out_of_range_filter_life_falls_back_to_the_default,
    wear::an_exhausted_filter_reports_zero,
} }

crate::scenarios! { [mb5, vb4] {
    filter_tag::needs_a_tag_for_the_top_favorite,
    filter_tag::needs_a_readable_tag_above_600,
    filter_tag::describes_its_filter,
    filter_tag::counts_the_filter_on_its_tag,
    filter_tag::leaves_a_silent_tag_alone,
    filter_tag::resets_a_hanging_reader,
} }
