//! TIM15 diagnostics are independent of any actuator or stall policy.
use super::{Machine, CA4, ZA3, ZA4, ZA4_V13, ZA5, ZA5_V18};

const ARM: u32 = 0x78;
const SAMPLES: u32 = 0x7c;
const STAMP: u32 = 0x80;
const OVERRUNS: u32 = 0x84;

fn edge(m: &Machine, high: bool) {
    let sys = &m.mcu.sys;
    sys.p.f4.drive_pin(sys, 0, 3, Some(high));
}

#[test]
fn all_fans_measure_rising_edges_across_counter_wrap_and_reset() {
    for board in [ZA3, ZA4_V13, ZA4, ZA5_V18, ZA5] {
        let mut m = board.boot();
        edge(&m, false);
        m.capture = true;
        m.write_input(ARM, 1);
        m.run_for(48_000);
        assert_eq!(m.output(ARM), 0);
        assert_eq!(m.output(SAMPLES), 0);
        let mut last = None;
        for i in 1..=5 {
            edge(&m, true);
            m.run_for(480_000);
            assert_eq!(m.output(SAMPLES), i);
            let now = m.output(STAMP) as u16;
            if let Some(previous) = last {
                assert_eq!(now.wrapping_sub(previous), 20_000);
            }
            last = Some(now);
            edge(&m, false);
            m.run_for(480_000);
            assert_eq!(m.output(SAMPLES), i);
            assert_eq!(m.output(OVERRUNS), 0);
            assert_eq!(m.output(0x28), 0);
        }
        m.write_input(ARM, 1);
        m.reset();
        board.startup(&mut m);
        for field in [ARM, SAMPLES, STAMP, OVERRUNS] {
            assert_eq!(m.output(field), 0);
        }
    }
}

#[test]
fn the_humidifier_has_no_fan_capture_path() {
    let mut m = CA4.boot();
    m.write_input(ARM, 1);
    m.run_for(48_000);
    assert_eq!(m.output(ARM), 0);
    assert_eq!(m.output(SAMPLES), 0);
}

#[test]
fn overcapture_is_visible_and_a_later_edge_recovers() {
    let mut m = ZA5.boot();
    m.capture = true;
    edge(&m, false);
    m.write_input(ARM, 1);
    m.run_for(48_000);
    // Two rising edges before the processor can read CCR2.
    for high in [true, false, true] {
        edge(&m, high);
    }
    m.run_for(48_000);
    assert_eq!(m.output(SAMPLES), 1);
    assert_eq!(m.output(OVERRUNS), 1);
    edge(&m, false);
    m.run_for(48_000);
    edge(&m, true);
    m.run_for(48_000);
    assert_eq!(m.output(SAMPLES), 2);
    assert_eq!(m.output(OVERRUNS), 1);
}
