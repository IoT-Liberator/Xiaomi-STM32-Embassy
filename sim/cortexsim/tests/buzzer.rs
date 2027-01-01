//! Key acknowledgement waveforms and buzzer behavior at fault and update entry.

#[path = "buzzer/chimes.rs"]
mod chimes;
mod harness;
#[path = "buzzer/fixed_pitch.rs"]
mod mb3;

crate::scenarios! { [meb1, mb5, vb4, za1] {
    chimes::plays_its_chimes_and_the_shared_acknowledgement,
    transfer::a_mode_key_uses_one_shared_acknowledgement_when_enabled,
    transfer::an_offline_key_tone_leaves_the_fan_clock_and_feedback_running,
    transfer::a_fault_silences_a_running_tone_without_a_reset,
    transfer::an_update_silences_a_running_tone,
} }

mod transfer {
    //! Sequenced notes use TIM14 with a chime on Elite and TIM8 elsewhere.
    use crate::harness::{
        run_ends::End,
        unit::{MiioLink, Unit},
    };

    fn tap_mode(u: &mut Unit) {
        u.press_and_release(u.panel().mode, 100);
        u.run(1300);
    }

    fn verify_key_tone(u: &mut Unit, start: u64) {
        let buzzer = u.transfer().buzzer.clone();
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
            let expected = if u.transfer().chime.is_some() {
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
    }

    /// The rear key changes brightness without changing the speed request.
    /// Restore a known Favorite from EEPROM, with no companion from reset.
    pub fn an_offline_key_tone_leaves_the_fan_clock_and_feedback_running() {
        let mut saved = Unit::running();
        let (s, p) = saved.ids().sound;
        saved.change(s, p, "true");
        saved.run(1500);
        let mut u = Unit::with_host(0);
        u.transfer().ee.borrow_mut().memory = saved.transfer().ee.borrow().memory.clone();
        u.run(8000);
        let clock = u.clock();
        assert_eq!(clock, saved.clock(), "did not restore Favorite offline");
        assert!(clock > 0);
        let fan = u.transfer().fan.clone();
        let starts = fan.borrow().run_episodes;
        let pulses = fan.borrow().fg_pulses;
        let start = u.transfer().now_ps();
        assert!(!u.transfer().buzzer.borrow().toggling());
        u.press_mask(u.panel().rear);
        for ms in (0..1500).step_by(5) {
            if ms == 150 {
                u.press_mask(0);
            }
            u.run(5);
            assert_eq!(u.clock(), clock, "fan clock changed at {ms} ms");
        }
        verify_key_tone(&mut u, start);
        assert_eq!(
            fan.borrow().run_episodes,
            starts,
            "clock stopped between samples"
        );
        assert!(fan.borrow().fg_pulses > pulses, "missing feedback");
        assert!(u.host().sent.is_empty(), "unexpected radio response");
        assert_eq!(u.resets(), 0);
    }

    pub fn a_mode_key_uses_one_shared_acknowledgement_when_enabled() {
        let mut u = Unit::running();
        let ids = u.ids();
        u.change(ids.sound.0, ids.sound.1, "true");
        let mode = u.get(ids.mode.0, ids.mode.1);
        let start = u.transfer().now_ps();
        let buzzer = u.transfer().buzzer.clone();
        let sys = u.transfer().mcu.sys.clone();
        if u.transfer().chime.is_some() {
            sys.watch_writes(Some((0x4002_0018, 0x4002_001c)));
        }
        assert!(!buzzer.borrow().toggling());
        tap_mode(&mut u);
        assert_ne!(u.get(ids.mode.0, ids.mode.1), mode, "mode key missed");
        verify_key_tone(&mut u, start);
        if u.transfer().chime.is_some() {
            let writes = sys.take_watched_writes();
            let start = writes
                .iter()
                .position(|w| w.2 & 2 != 0)
                .expect("no key strike");
            let end = writes[start + 1..]
                .iter()
                .find(|w| w.2 & (2 << 16) != 0)
                .expect("key strike held");
            let clock = sys.p.soc.clocks.borrow();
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
        assert_eq!(
            buzzer.borrow().toggling_ps(start, u.transfer().now_ps()),
            0,
            "chirp despite disabled setting"
        );
    }

    fn wait_for_tone(u: &mut Unit, message: &str) {
        for _ in 0..100 {
            if u.transfer().buzzer.borrow().toggling() {
                return;
            }
            u.run(1);
        }
        assert!(u.transfer().buzzer.borrow().toggling(), "{message}");
    }

    /// With a damaged record the fault path must halt. Otherwise resetting
    /// the peripherals could hide a failure to silence the buzzer.
    pub fn a_fault_silences_a_running_tone_without_a_reset() {
        let mut u = Unit::running();
        assert_eq!(u.get(91, 1), "1");
        u.damage_attempt_record();
        let sys = u.transfer().mcu.sys.clone();
        u.change(91, 21, "3");
        wait_for_tone(&mut u, "identify did not sound");
        u.end(End::Fault);
        u.run(5);
        assert_eq!(u.clock(), 0);
        assert!(
            !u.transfer().buzzer.borrow().toggling(),
            "buzzer not silenced"
        );
        if u.transfer().chime.is_some() {
            assert!(!sys.p.st.level(0, 1), "chime strike active");
        }
        u.run(2000);
        assert!(!u.transfer().buzzer.borrow().toggling());
        assert_eq!(u.resets(), 0, "a reset could hide a running tone");
    }

    /// Update hold preempts an active acknowledgement and suppresses new tones.
    pub fn an_update_silences_a_running_tone() {
        let mut u = Unit::running();
        assert_eq!(u.get(91, 1), "1");
        u.change(91, 21, "3");
        wait_for_tone(&mut u, "identify did not sound");
        let buzzer = u.transfer().buzzer.clone();

        // Hold the reply to a real poll. A short Identify tone can finish
        // between polls, so use a rear-key acknowledgement if it has ended.
        let start = u.now_ms();
        u.board.host_silent(true);
        u.wait_line("get_down", 1000, start + 1).unwrap();
        if !buzzer.borrow().toggling() {
            u.press_and_release(u.panel().rear, 100);
            wait_for_tone(&mut u, "rear key did not sound");
        }
        assert_ne!(u.clock(), 0, "fan stopped before update");
        u.board.host_write_raw("down update_fw");
        u.board.host_silent(false);
        while u.clock() != 0 && u.now_ms() - start < 1000 {
            u.run(1);
        }
        assert_eq!(u.clock(), 0, "update did not stop the fan");
        // The receiver also silences the buzzer, possibly in the same 1 ms
        // step. Check from the observed fan pin transition, not the next poll.
        let stopped_ps = u.transfer().fan.borrow().last_stop_us * 1_000_000;
        u.run(350);
        assert_eq!(u.resets(), 0, "a reset could hide a running tone");
        assert_eq!(
            buzzer
                .borrow()
                .toggling_ps(stopped_ps, u.transfer().now_ps()),
            0,
            "buzzer still active after update stopped the fan"
        );
        assert!(!buzzer.borrow().toggling(), "tone after the update signal");
    }
}
