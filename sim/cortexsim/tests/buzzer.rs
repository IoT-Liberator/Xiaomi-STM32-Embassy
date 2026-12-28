//! Key acknowledgement waveforms and buzzer behavior at fault and update entry.

mod harness;
#[path = "buzzer/fixed_pitch.rs"]
mod mb3;

crate::scenarios! { [meb1, mb5, vb4, za1] {
    transfer::a_mode_key_uses_one_shared_acknowledgement_when_enabled,
    transfer::a_fault_silences_a_running_tone_without_a_reset,
    transfer::an_update_uses_the_board_tone_then_falls_silent,
} }

mod transfer {
    //! Sequenced notes use TIM14 with a chime on Elite and TIM8 elsewhere.
    use crate::harness::{
        run_ends::End,
        unit::{MiioLink, Unit},
    };

    fn tap_mode(u: &mut Unit) {
        match u.id {
            "meb1" => u.transfer().set_touch(2),
            "za1" => u.transfer().set_key(0, true),
            _ => u.transfer().set_key(1, true),
        }
        u.run(100);
        match u.id {
            "meb1" => u.transfer().set_touch(0),
            "za1" => u.transfer().set_key(0, false),
            _ => u.transfer().set_key(1, false),
        }
        u.run(1300);
    }

    pub fn a_mode_key_uses_one_shared_acknowledgement_when_enabled() {
        let mut u = Unit::running();
        let ids = u.ids();
        u.change(ids.sound.0, ids.sound.1, "true");
        let mode = u.get(ids.mode.0, ids.mode.1);
        let start = u.transfer().now_ps();
        let buzzer = u.transfer().buzzer.clone();
        let sys = u.transfer().mcu.sys.clone();
        if u.id == "meb1" {
            sys.watch_writes(Some((0x4002_0018, 0x4002_001c)));
        }
        assert!(!buzzer.borrow().toggling());
        tap_mode(&mut u);
        assert_ne!(u.get(ids.mode.0, ids.mode.1), mode, "mode key missed");
        let end = u.transfer().now_ps();
        {
            let out = buzzer.borrow();
            let mut pitches = out
                .history
                .iter()
                .filter(|(at, w)| *at >= start && (0.01..0.99).contains(&w.duty()))
                .map(|(_, w)| w.freq_hz());
            let first = pitches.next().expect("key acknowledgement missing");
            // A 2445 Hz request is 408.998 µs. The 1 MHz timer uses 408 µs.
            let expected_hz = 1_000_000.0 / 408.0;
            for hz in std::iter::once(first).chain(pitches) {
                assert!(
                    (hz - expected_hz).abs() < 0.1,
                    "key acknowledgement pitch: {hz} Hz"
                );
            }
            let duration_us = out.toggling_ps(start, end) / 1_000_000;
            let expected = if u.id == "meb1" {
                997_000..=1_003_000
            } else {
                98_000..=102_000
            };
            assert!(
                expected.contains(&duration_us),
                "key acknowledgement lasted {duration_us} µs",
            );
            assert!(!out.toggling(), "key acknowledgement did not end");
        }
        if u.id == "meb1" {
            let writes = sys.take_watched_writes();
            let start = writes
                .iter()
                .position(|w| w.2 & 2 != 0)
                .expect("no key strike");
            let end = writes[start + 1..]
                .iter()
                .find(|w| w.2 & (2 << 16) != 0)
                .expect("key strike held");
            let clock = sys.p.f4.clocks.borrow();
            let ns = clock.ns(end.0) - clock.ns(writes[start].0);
            assert!(
                (5_900_000..=6_100_000).contains(&ns),
                "key strike lasted {ns} ns"
            );
        }
        u.change(ids.sound.0, ids.sound.1, "false");
        let mode = u.get(ids.mode.0, ids.mode.1);
        let start = u.transfer().now_ps();
        tap_mode(&mut u);
        assert_ne!(u.get(ids.mode.0, ids.mode.1), mode, "muted mode key missed");
        assert_eq!(buzzer.borrow().toggling_ps(start, u.transfer().now_ps()), 0);
    }

    /// With a damaged record the fault path must halt. Otherwise resetting
    /// the peripherals could hide a failure to silence the buzzer.
    pub fn a_fault_silences_a_running_tone_without_a_reset() {
        let mut u = Unit::running();
        assert_eq!(u.get(91, 1), "1");
        assert_eq!(u.failed_starts(), Some(0));
        let high = if u.id == "meb1" {
            0x4000_2870
        } else {
            0x4000_6c24
        };
        let sys = u.transfer().mcu.sys.clone();
        sys.p.probe_write(&sys, high, 4, 0);
        assert_eq!(u.failed_starts(), None);
        u.change(91, 21, "3");
        for _ in 0..100 {
            if u.transfer().buzzer.borrow().toggling() {
                break;
            }
            u.run(1);
        }
        assert!(
            u.transfer().buzzer.borrow().toggling(),
            "identify did not sound"
        );
        u.end(End::Fault);
        u.run(5);
        assert_eq!(u.clock(), 0);
        assert!(
            !u.transfer().buzzer.borrow().toggling(),
            "buzzer not silenced"
        );
        if u.id == "meb1" {
            assert!(!sys.p.f4.level(0, 1), "chime strike active");
        }
        u.run(2000);
        assert!(!u.transfer().buzzer.borrow().toggling());
        assert_eq!(u.resets(), 0, "a reset could hide a running tone");
    }

    /// The update offer drives the tone output on 4 and 4 Pro. Smartmi has no
    /// update tone. Elite stops the sequencer when it takes the file.
    pub fn an_update_uses_the_board_tone_then_falls_silent() {
        let mut u = Unit::running();
        let expected = match u.id {
            "meb1" => None,
            "mb5" => Some(3171),
            "vb4" => Some(1976),
            "za1" => None,
            _ => unreachable!(),
        };
        let buzzer = u.transfer().buzzer.clone();
        assert!(!buzzer.borrow().toggling());
        let sys = u.transfer().mcu.sys.clone();
        if u.id == "meb1" {
            sys.watch_writes(Some((0x4002_0018, 0x4002_001c)));
        }
        let start = buzzer.borrow().history.len();
        u.host().queue.push_back("down update_fw".into());
        for _ in 0..1000 {
            u.run(1);
            if u.clock() == 0 {
                break;
            }
        }
        assert_eq!(u.clock(), 0, "update did not stop the fan");
        u.run(350);
        assert_eq!(u.resets(), 0, "a reset could hide a running tone");
        let b = buzzer.borrow();
        assert!(!b.toggling(), "tone after the update signal");
        let heard = b.history[start..]
            .iter()
            .find(|(_, wave)| (0.01..0.99).contains(&wave.duty()))
            .map(|(_, wave)| wave.freq_hz().round() as u32);
        if u.id == "meb1" {
            // The receiver stops PA1 before the six-millisecond strike
            // has elapsed. The first pitched note has not started yet.
            let writes = sys.take_watched_writes();
            let start = writes.iter().position(|w| w.2 & 2 != 0).expect("no strike");
            let end = writes[start + 1..]
                .iter()
                .find(|w| w.2 & (2 << 16) != 0)
                .expect("strike held");
            let clock = sys.p.f4.clocks.borrow();
            let ns = clock.ns(end.0) - clock.ns(writes[start].0);
            assert!((1..6_000_000).contains(&ns), "strike lasted {ns} ns");
            assert!(!sys.p.f4.level(0, 1));
        }
        // The timer counts whole microseconds per period.
        let expected = expected.map(|hz| (1_000_000.0 / (1_000_000 / hz) as f64).round() as u32);
        assert_eq!(heard, expected, "update tone");
    }
}
