//! Filter wear, authenticated usage and motor startup with and without a tag.
mod harness;

#[path = "filter/checkpoint.rs"]
mod checkpoint;
#[path = "filter/filter_tag.rs"]
mod filter_tag;
#[path = "filter/wear.rs"]
mod wear;

mod checkpoints {
    crate::scenarios! { [mb3, meb1, mb5, vb4, za1] {
        checkpoint::repeated_uart_reads_do_not_accelerate_filter_wear,
        checkpoint::scheduled_filter_checkpoint_adopts_greater_same_tag_use,
        checkpoint::explicit_filter_commands_can_lower_same_tag_use,
        checkpoint::explicit_filter_reduction_survives_reader_reset,
        checkpoint::reader_loss_requires_a_new_read_for_write_access,
        checkpoint::opening_after_the_filter_info_read_cancels_the_write,
        checkpoint::opening_during_the_filter_use_read_cancels_the_write,
    } }
}

crate::scenarios! { [mb3] {
    filter_tag::closing_the_door_recovers_a_silent_reader,
    filter_tag::slot_reader_recovers_without_a_door_edge,
    filter_tag::the_reader_reset_pin_is_released_before_bus_access,
    filter_tag::a_rejected_tag_is_not_read_or_written,
    filter_tag::without_a_tag_the_reader_reports_none,
    filter_tag::closing_the_door_reads_the_tag_again,
    filter_tag::startup_reads_the_tag_without_writing_it,
    filter_tag::startup_authenticates_the_fixed_example_on_the_first_try,

    wear::stored_filter_values_are_reported,
    wear::a_counter_accepts_the_first_tag_when_its_use_is_greater,
    wear::an_erased_counter_without_a_tag_still_counts_machine_runtime,
    wear::a_new_tag_cannot_roll_back_a_valid_counter_without_a_saved_uid,
    wear::heavy_air_wears_at_twice_the_rate,
    wear::medium_air_wears_at_one_and_a_half_times_the_rate,
    wear::clean_air_wears_at_the_base_rate,
    wear::a_stopped_fan_does_not_wear_the_filter,
    wear::an_unrecognised_eeprom_gives_no_filter_values,
    wear::an_out_of_range_filter_life_falls_back_to_the_default,
    wear::an_exhausted_filter_reports_zero,
    wear::requires_current_readable_tag_to_set_use,
    wear::compares_a_returning_tag_after_an_unreadable_replacement,
    wear::recovers_an_interrupted_filter_binding_from_its_tag,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    filter_tag::describes_its_filter,
    filter_tag::favorite_speed_does_not_depend_on_the_reader,
    filter_tag::tag_authentication_changes_accounting_not_motor_speed,
    filter_tag::clean_air_wears_at_the_base_rate,
    filter_tag::heavy_air_wears_at_twice_the_rate,
    filter_tag::a_coarse_index_can_drive_wear_without_high_fine_particles,
    filter_tag::an_exhausted_filter_reports_zero,
    filter_tag::hours_can_only_be_written_to_the_current_tag,
    filter_tag::counts_the_filter_on_its_tag,
    filter_tag::does_not_wear_while_powered_off,
    filter_tag::finds_a_new_tag_after_failed_scans,
    filter_tag::retries_after_the_selected_tag_is_replaced,
    filter_tag::leaves_a_silent_tag_alone,
    filter_tag::reads_again_when_the_reader_answers,
    filter_tag::resets_a_hanging_reader,
} }
