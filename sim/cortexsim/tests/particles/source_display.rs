//! Inspect the OLED RAM produced by each packed firmware. Name and page
//! durations are bracketed by the physical panel refresh. The renderer
//! tests check the exact millisecond boundaries independently of the bus.

use crate::{
    external_air::Companion,
    harness::{
        golden,
        unit::{MiioLink, Unit},
    },
};

type Area = (usize, usize, usize, usize);
const DIGITS: Area = (0, 19, 105, 68);
const NAME: Area = (0, 73, 80, 95);
const NETWORK_AND_MODE: Area = (84, 73, 127, 95);
const DETAIL_TITLE: Area = (0, 0, 92, 18);

fn pixels(frame: &[u8], (left, top, right, bottom): Area) -> Vec<u8> {
    assert_eq!(frame.len(), 128 * 96);
    frame
        .as_chunks::<128>()
        .0
        .iter()
        .take(bottom + 1)
        .skip(top)
        .flat_map(|row| row[left..=right].iter().copied())
        .collect()
}

#[track_caller]
fn matches(frame: &[u8], area: Area, name: &str) {
    let (size, reference) = golden(name);
    assert_eq!(size, (128, 96));
    let differences = pixels(frame, area)
        .into_iter()
        .zip(pixels(&reference, area))
        .filter(|(p, q)| p != q)
        .count();
    assert_eq!(differences, 0, "OLED {area:?} differs from {name}");
}

/// Elapsed seconds in the top-right corner depend on UART poll timing.
#[track_caller]
fn detail(frame: &[u8], name: &str) {
    matches(frame, DETAIL_TITLE, name);
    matches(frame, (0, 19, 127, 95), name);
}

fn room() -> Companion {
    let mut c = Companion::connected();
    c.observe(1, 1, 60_000, 0x31, &[34, 230, 480]);
    c.observe(2, 1, 60_000, 5, &[20, 80]);
    c.set(57, &[1]);
    c.board.run(500);
    c
}

pub fn binding_indicates_the_demand_source() {
    let mut c = Companion::connected();
    // Hold the Wi-Fi symbol steady instead of comparing different phases of its animation.
    c.board.host().network = "cloud".into();
    c.board
        .host()
        .queue
        .push_back("down MIIO_net_change cloud".into());
    c.board.run(500);
    let base = c.board.frame();
    let climate = pixels(&base, NAME);
    let status = pixels(&base, NETWORK_AND_MODE);
    c.observe(1, 1, 60_000, 1, &[34]);
    c.observe(2, 1, 60_000, 5, &[20, 80]);
    c.set(57, &[1]);
    let began = c.board.now_ms();
    c.board.run(500);
    let frame = c.board.frame();
    matches(&frame, DIGITS, "binding_coarse");
    matches(&frame, NAME, "binding_coarse");
    matches(&frame, (106, 20, 127, 68), "binding_coarse");
    assert_eq!(pixels(&frame, NETWORK_AND_MODE), status);
    let icons = (37, 0, 95, 16);
    let badge = match c.board.expected().air_treatment_pins.len() {
        0 => "binding_coarse",
        1 => "binding_ionizer",
        2 => "binding_plasma_uv",
        _ => unreachable!(),
    };
    matches(&frame, (0, 0, 127, 16), badge);
    assert_ne!(pixels(&frame, icons), pixels(&base, icons));
    assert_ne!(pixels(&frame, NAME), climate);

    // Updating the same dominant source leaves the original deadline intact.
    c.board.run(1000);
    c.observe(2, 2, 60_000, 5, &[21, 81]);
    c.coarse_demand();
    c.board.run(began + 2650 - c.board.now_ms());
    matches(&c.board.frame(), NAME, "binding_coarse");
    c.board.run(900);
    let after = c.board.frame();
    assert_eq!(pixels(&after, NAME), climate);
    assert_eq!(pixels(&after, icons), pixels(&frame, icons));
    assert_eq!(pixels(&after, NETWORK_AND_MODE), status);

    c.observe(1, 2, 60_000, 1, &[1234]);
    c.board.run(500);
    matches(&c.board.frame(), DIGITS, "binding_four_digits");
    c.set(57, &[0]);
    c.board.run(500);
    let returned = c.board.frame();
    assert_eq!(pixels(&returned, DIGITS), pixels(&base, DIGITS));
    assert_eq!(pixels(&returned, icons), pixels(&base, icons));
    matches(&returned, NAME, "binding_local");
    c.board.run(3000);
    assert_eq!(pixels(&c.board.frame(), NAME), climate);
    assert_eq!(c.board.resets(), 0);
}

/// With these sources the comparison has PM2.5 and PM10 pages. ALPSTUGA
/// contributes only PM2.5 to the comparison. Its climate is a detail.
pub fn source_pages_and_cancellation() {
    let mut c = room();
    c.board.run(3000);
    let main = pixels(&c.board.frame(), DIGITS);
    c.set(59, &[1]);
    c.board.run(450);
    let first = c.board.frame();
    matches(&first, (0, 0, 127, 95), "binding_compare_pm25");
    assert_ne!(pixels(&first, DIGITS), main);
    c.board.run(3000);
    let second = c.board.frame();
    assert_ne!(pixels(&first, DETAIL_TITLE), pixels(&second, DETAIL_TITLE));
    assert_ne!(pixels(&second, DIGITS), main);
    c.board.run(3000);
    assert_eq!(pixels(&c.board.frame(), DIGITS), main);
    c.register(2, 7, "4 Pro");
    c.observe(2, 2, 60_000, 7, &[20, 6, 80]);
    c.set(59, &[2]);
    c.board.run(450);
    let local = c.board.frame();
    assert_ne!(pixels(&local, DIGITS), main);
    c.board.run(3000);
    detail(&c.board.frame(), "binding_details_alpstuga");
    c.board.run(3000);
    detail(&c.board.frame(), "binding_details_four_pro");
    c.board.run(3000);
    assert_eq!(pixels(&c.board.frame(), DIGITS), main);

    c.set(59, &[3, 1, 0]);
    // A retried SET cannot restart the five-second presentation.
    let started = c.board.now_ms();
    let retry = c.last_write(59);
    c.board.run(1500);
    assert_eq!(c.board.ask(&retry), "result 91 59 0");
    c.board.run(started + 4650 - c.board.now_ms());
    detail(&c.board.frame(), "binding_details_alpstuga");
    c.board.run(800);
    assert_eq!(pixels(&c.board.frame(), DIGITS), main);
    c.set(59, &[3, 2, 0]);
    c.board.run(450);
    detail(&c.board.frame(), "binding_details_four_pro");
    c.set(59, &[0]);
    c.board.run(450);
    assert_eq!(pixels(&c.board.frame(), DIGITS), main);
    assert_eq!(c.board.resets(), 0);
}

/// The mode tap is touch on the slot controller, a touch channel on
/// Elite, the front button on Smartmi and a distinct key on 4 and 4 Pro.
fn mode_tap(u: &mut Unit) {
    for pressed in [true, false] {
        if u.board.b.dedicated_touch.is_some() {
            u.board.b.set_dedicated_touch(pressed);
        } else if u.board.b.touch.is_some() {
            u.board.b.set_touch(u8::from(pressed) << 1);
        } else {
            u.board.b.set_key(usize::from(u.id != "za1"), pressed);
        }
        u.run(if pressed { 200 } else { 500 });
    }
}

pub fn normal_controls_keep_priority() {
    let mut c = room();
    let ids = c.board.ids();
    c.register(2, 7, "4 Pro");
    c.observe(2, 2, 60_000, 7, &[20, 6, 80]);
    c.set(59, &[3, 2, 0]);
    c.board.run(450);
    detail(&c.board.frame(), "binding_details_four_pro");
    mode_tap(&mut c.board);
    assert_eq!(c.board.get(ids.mode.0, ids.mode.1), "1", "first tap lost");
    c.board.run(11_000);
    assert!(!c.board.panel_lit());
    c.set(59, &[1]);
    c.board.run(500);
    assert!(!c.board.panel_lit());
    assert_eq!(c.board.get(ids.mode.0, ids.mode.1), "1");
    assert!(c.board.keeps(ids.mode, "0"));
    assert!(c.board.keeps(ids.lock, "true"));
    c.board.run(3500);
    let locked = pixels(&c.board.frame(), DIGITS);
    c.set(59, &[1]);
    c.board.run(500);
    assert_eq!(pixels(&c.board.frame(), DIGITS), locked);
    assert!(c.board.keeps(ids.lock, "false"));
    c.board.change(91, 20, r#""298,00000000000,0000-000-0000""#);
    c.board.run(500);
    matches(&c.board.frame(), (0, 0, 86, 95), "qr_pairing");
    c.set(59, &[2]);
    c.board.run(500);
    matches(&c.board.frame(), (0, 0, 86, 95), "qr_pairing");
    c.board.change(91, 20, "\"\"");
    let dark = if matches!(c.board.id, "mb3" | "za1") {
        "2"
    } else {
        "0"
    };
    assert!(c.board.keeps(ids.light, dark));
    c.board.run(5000);
    assert!(!c.board.panel_lit());
    c.set(59, &[2]);
    c.board.run(500);
    assert!(!c.board.panel_lit());
    assert!(c.board.keeps(ids.power, "false"));
    c.board.run(3000);
    c.set(59, &[3, 1, 0]);
    c.board.run(500);
    assert!(!c.board.panel_lit());
    assert_eq!(c.board.clock(), 0);
    assert_eq!(c.board.resets(), 0);
}
