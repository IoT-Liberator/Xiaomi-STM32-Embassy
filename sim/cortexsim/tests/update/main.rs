//! Firmware update from the running application to reset. These scenarios
//! follow the receivers selected by mcu/apps/purifier/src/runtime/update.rs.
//! - 3H → slot_flag.rs checks the handover to the slot loader.
//! - Elite → receiver.rs checks staging and validation before reset.
//! - 4, 4 Pro and Smartmi → page_mark.rs checks the request to their loader.
//!
//! A stalled handover must not consume a restart attempt.
//!
//! For the opposite direction see ../handoff.rs. Execution of the original
//! 3H loader is tested separately in sim/stock-bootloader.
#[path = "../harness/mod.rs"]
mod harness;

mod filter;
mod handover;
mod page_mark;
mod radio_progress;
mod receiver;
mod slot_flag;

crate::scenarios! { [mb3] {
    slot_flag::the_running_image_is_described_on_service_91,
    slot_flag::slot_metadata_cannot_change_the_running_version,
    slot_flag::miio_update_fw_stops_the_fan_writes_only_the_flag_and_resets,
    slot_flag::the_flag_erase_uses_x8_and_takes_400_ms,
    slot_flag::reset_during_the_erase_tears_only_the_start_of_the_sector,
    slot_flag::an_untouched_torn_erase_preserves_the_sector,
    slot_flag::an_update_works_for_a_host_that_never_probed_service_91,
    slot_flag::the_stopped_fan_wakes_the_update_without_more_host_traffic,
    filter::filter_use_survives_update_handover,
    handover::quiet_feedback_allows_handover_without_the_host,
    handover::continuing_feedback_delays_handover_until_the_deadline,
    handover::a_stop_during_the_hand_over_does_not_count,
} }

crate::scenarios! { [meb1] {
    receiver::takes_a_whole_file_and_marks_it,
    receiver::leaves_a_damaged_or_incomplete_file_unmarked,
    receiver::asks_again_for_a_disturbed_block,
    receiver::noise_cannot_keep_the_receiver_alive,
    receiver::starts_again_after_a_silent_cancelled_or_too_long_transfer,
    receiver::survives_a_power_cut_at_any_moment_of_an_update,
    receiver::ignores_what_the_host_sends_during_the_erase,
    receiver::ends_a_hang_in_the_transfer,
} }

crate::scenarios! { [mb5, vb4, za1] {
    page_mark::the_unit_gives_way_to_its_loader_on_request_or_after_failed_starts,
    page_mark::radio_silence_never_marks_a_page_for_the_loader,
    filter::filter_use_survives_update_handover,
    handover::quiet_feedback_allows_handover_without_the_host,
    handover::continuing_feedback_delays_handover_until_the_deadline,
    handover::a_stop_during_the_hand_over_does_not_count,
} }
