//! ESP32 progress is a network notification. It must update the OLED
//! without entering the controller's loader or taking over motor drive.

use crate::harness::{
    golden,
    unit::{MiioLink, Unit},
};

fn notify(u: &mut Unit, state: &str) -> Vec<u8> {
    u.host().network = state.split_ascii_whitespace().next().unwrap().into();
    u.host()
        .queue
        .push_back(format!("down MIIO_net_change {state}"));
    // The following response proves the host command left the queue.
    assert_eq!(u.get(91, 1), "1");
    u.run(500);
    assert!(u.panel_lit());
    assert_eq!(u.resets(), 0);
    u.frame()
}

fn matches(frame: &[u8], reference: &[u8], what: &str) {
    assert_eq!(frame.len(), 128 * 96);
    assert_eq!(frame.len(), reference.len());
    let diff = frame.iter().zip(reference).filter(|(l, r)| l != r).count();
    assert_eq!(diff, 0, "pixels different from {what}");
}

/// The stock form has no percent. Known steps are explicit, not timers.
/// The last pixel of the fill changes between 99 and 100.
#[test]
fn progress_reaches_one_hundred_only_on_radio_confirmation() {
    let mut u = Unit::running();
    let clock = u.clock();
    let (_, unknown) = golden("update_unknown");
    let (_, writing) = golden("update");
    matches(&notify(&mut u, "updating"), &unknown, "unknown progress");
    matches(&notify(&mut u, "updating 42"), &writing, "42 percent");
    let diagnostics = notify(&mut u, "updating 99");
    assert!(
        diagnostics != writing,
        "diagnostics never reached 99 percent"
    );
    let status = notify(&mut u, "offline");
    assert!(status != diagnostics, "network change kept the update page");
    for state in ["updating 51", "updating 99", "updating"] {
        matches(
            &notify(&mut u, state),
            &diagnostics,
            "highest diagnostic step",
        );
    }
    let confirmed = notify(&mut u, "updating 100");
    let end_of_bar = 51 * 128 + 112;
    assert!(
        diagnostics[end_of_bar] < confirmed[end_of_bar],
        "bar stuck at 99 percent"
    );
    matches(&notify(&mut u, "updating 42"), &writing, "new session");
    assert_eq!(u.clock(), clock);
}

#[test]
fn restarting_progress_clears_the_previous_bar_without_masking_a_contact() {
    let mut u = Unit::running();
    let (_, writing) = golden("update");
    let first = notify(&mut u, "updating 0");
    let later = notify(&mut u, "updating 90");
    assert!(first != later, "no progress pixels changed");
    matches(&notify(&mut u, "updating 0"), &first, "explicit restart");
    matches(&notify(&mut u, "updating 42"), &writing, "new bar");
    assert!(u.clock() > 0);
    u.door(true);
    u.run(50);
    assert_eq!(u.clock(), 0, "host progress hid the interlock");
    assert_eq!(u.resets(), 0);
}
