//! The 3H's buzzer, by the waveform on PC8 (TIM8_CH3). It sounds while the pin toggles.

use crate::harness::{
    image::{slot_with_clean_air, slot_with_host},
    peripherals::key_events_between,
    profile::hz,
    sim::{MiioLink, SlotSim},
};

const BOOT_EXTRA_MS: u64 = 4000;

/// A 100 ms back press, sampled every 5 ms from the press.
fn press_back_and_sample(s: &mut SlotSim) -> Vec<bool> {
    s.button(true);
    let mut v = s.sample_buzzer(100, 5);
    s.button(false);
    v.extend(s.sample_buzzer(400, 5));
    v
}

fn silent(s: &mut SlotSim, ms: u64, step: u64, msg: &str) {
    let t0 = s.b.now_ps();
    let v = s.sample_buzzer(ms, step);
    if v.contains(&true) {
        let b = s.b.buzzer.borrow();
        let h: Vec<_> = b
            .history
            .iter()
            .rev()
            .take(4)
            .map(|(t, w)| ((*t as i64 - t0 as i64) / 1_000_000, w.freq_hz() as u32))
            .collect();
        panic!(
            "{msg}: samples {v:?}; last changes (us from the window, Hz) {h:?}; log tail {:?}",
            s.log().iter().rev().take(4).collect::<Vec<_>>()
        );
    }
}

#[test]
fn the_buzzer_waits_for_settings_and_chirps_at_2445_hz() {
    let mut s = slot_with_host();
    silent(&mut s, 1000, 10, "sounded before settings were read");
    let start = s.b.now_ps();
    s.run(3000);
    let elapsed = s.b.buzzer.borrow().toggling_ps(start, s.b.now_ps()) / 1_000_000;
    assert!(
        (97_000..=103_000).contains(&elapsed),
        "startup chirp lasted {elapsed} µs"
    );
    let (psc, arr) = (s.read32(0x4001_0428), s.read32(0x4001_042C));
    let hz = f64::from(firmware_scenarios::clock_trial::selected().mhz) * 1e6
        / ((psc + 1) as f64 * (arr + 1) as f64);
    assert!((2444.0..=2447.0).contains(&hz), "wrong frequency {hz}");
    // And on the pin: the first chirp's tone.
    s.button(true);
    let mut f = 0.0;
    for _ in 0..100 {
        s.run(1);
        f = s.b.buzzer.borrow().freq_hz();
        if f > 0.0 {
            break;
        }
    }
    s.button(false);
    assert!((2444.0..=2447.0).contains(&f), "pin tone {f} Hz");
}

#[test]
fn a_button_chirps_without_a_link_and_with_buzzer_enabled() {
    let mut s = slot_with_host();
    s.run(300);
    let n = press_back_and_sample(&mut s).iter().filter(|&&b| b).count();
    assert!(
        (18..=22).contains(&n),
        "offline chirp duration incorrect ({n})"
    );
    s.establish();
    s.change(5, 1, "true");
    let n = press_back_and_sample(&mut s).iter().filter(|&&b| b).count();
    assert!(
        (18..=22).contains(&n),
        "enabled chirp duration incorrect ({n})"
    );
    // The chirp length on the pin, exactly.
    let b = s.b.buzzer.borrow();
    let last_on = b
        .history
        .iter()
        .rev()
        .find(|h| matches!(h.1, cortexsim_core::f4::Wave::Periodic { .. }))
        .unwrap()
        .0;
    let duration_us = b.toggling_ps(last_on, u64::MAX) / 1_000_000;
    assert!(
        (97_000..=103_000).contains(&duration_us),
        "chirp lasted {duration_us} µs"
    );
}

#[test]
fn buzzer_setting_suppresses_chirps_but_not_presses() {
    let mut s = slot_with_host();
    s.establish();
    s.change(5, 1, "false");
    let before = s.key_counts();
    assert!(
        !press_back_and_sample(&mut s).contains(&true),
        "chirp despite disabled setting"
    );
    assert!(
        !key_events_between(before, s.key_counts()).is_empty(),
        "the press was not recognised"
    );
}

#[test]
fn update_hold_silences_the_panel() {
    let mut s = slot_with_host();
    s.establish();
    // The EEPROM read-out (blocking, at the 100 kHz bus rate, the first
    // ~2 s) and the frames of the boot logo (blocking SPI, the first ~3.4 s)
    // keep the control task from the line, past the first silent sample:
    // start after both (CortexSim's docs/SCENARIO_TIMING.md).
    s.run(BOOT_EXTRA_MS);
    s.change(5, 1, "true");
    s.host_silent(true);
    let now = s.now_ms();
    s.wait_line("get_down", 2000, now).unwrap();
    s.button(true);
    let mut sounding = false;
    // The press is seen after the 30 ms debounce at a
    // 10 ms poll, so the chirp starts 30-40 ms after the press plus the
    // panel's reaction, 43 ms (CortexSim's docs/SCENARIO_TIMING.md).
    for _ in 0..30 {
        s.run(2);
        sounding = s.buzzer_sounding();
        if sounding {
            break;
        }
    }
    assert!(sounding, "the press did not chirp");
    s.host_write_raw("down update_fw");
    // The press redraws the panel, a 6 KiB frame sent with
    // blocking SPI at 7 MHz (SPI2 BR=/4 of 28 MHz), which holds the beep
    // task for ~10 ms; the tone stops ~14.4 ms after the line
    // (CortexSim's docs/SCENARIO_TIMING.md).
    s.run(20);
    silent(&mut s, 30, 2, "tone during update hold");
    s.button(false);
    silent(&mut s, 100, 10, "tone during update hold");
    s.button(true);
    silent(&mut s, 100, 10, "tone during update hold");
    s.button(false);
    silent(&mut s, 400, 10, "tone during update hold");
    // The hand-over then resets the chip (stock
    // flag protocol) and the core waits, as under the stock loader.
    s.run(1500);
    assert_eq!(s.b.reset_log.len(), 1, "no system reset after update_fw");
    assert_eq!(s.read32(0x0800_8000) & 0xFF, 1, "flag byte not programmed");
    assert_eq!(s.read32(0xE000_ED08), 0, "VTOR not at its reset value");
    assert_eq!(
        s.read32(0x4000_0C2C),
        0xFFFF_FFFF,
        "TIM5 ARR not at its reset value"
    );
    assert!(!s.buzzer_sounding());
}

#[test]
fn the_fan_clock_is_unchanged_by_buzzer_requests() {
    let mut s = slot_with_clean_air();
    s.establish();
    s.wait_for_clock(hz::LOWEST, 4000)
        .expect("fan did not start");
    s.change(5, 1, "true");
    s.button(true);
    s.run(100);
    s.button(false);
    for _ in 0..50 {
        s.run(10);
        assert_eq!(s.clock(), hz::LOWEST);
    }
}
