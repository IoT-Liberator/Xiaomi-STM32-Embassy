//! Front-panel gestures from debounced edges through confirmation or cancellation.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

use purifier_ui::keys::{Controls, Effect, Input, Key};
use purifier_ui::screens::{BrightnessView, Functions, ModeView};
use purifier_ui::{ConfirmAction, HoldAction, NetUi, Note, Overlay, Status, Ui};

/// Start of every scene: after the boot logo, panel awake.
const T0: u64 = 20_000;

fn st() -> Status {
    Status {
        powered: true,
        mode: ModeView::Auto,
        pm25: Some(12),
        temp: Some(22),
        temp_unit: purifier_ui::screens::TempUnit::Celsius,
        rh: Some(45),
        net: NetUi::Online,
        child_lock: false,
        door_open: false,
        cover_open: false,
        functions: Functions::default(),
        secondary: None,
        fault: None,
        update: None,
        brightness: BrightnessView::Bright,
        sound: true,
        matter: true,
        original: false,
        air: Default::default(),
    }
}

struct Rig {
    panel: Controls,
    ui: Ui,
    st: Status,
    now: u64,
    effects: Vec<Effect>,
}

impl Rig {
    fn new(st: Status) -> Self {
        let mut ui = Ui::with_profile(purifier_ui::Profile::THREE_H);
        ui.input(T0);
        Self {
            panel: Controls::new(&purifier_profiles::wire::MB3),
            ui,
            st,
            now: T0,
            effects: Vec::new(),
        }
    }

    fn edge(&mut self, key: Key, down: bool) {
        let out = self
            .panel
            .sample(self.now, Input::Edge(key, down), &self.st, &mut self.ui);
        self.effects.extend(out.iter());
    }

    /// Let `ms` pass in 100 ms ticks.
    fn wait(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.now = (self.now + 100).min(end);
            let out = self
                .panel
                .sample(self.now, Input::Tick, &self.st, &mut self.ui);
            self.effects.extend(out.iter());
        }
    }

    fn hold(&mut self, key: Key, ms: u64) {
        self.edge(key, true);
        self.wait(ms);
        self.edge(key, false);
    }

    fn both(&mut self, ms: u64) {
        self.edge(Key::Touch, true);
        self.wait(200);
        self.edge(Key::Back, true);
        self.wait(ms);
        self.edge(Key::Back, false);
        self.edge(Key::Touch, false);
    }

    /// Effects other than sounds and telemetry.
    fn actions(&self) -> Vec<Effect> {
        self.effects
            .iter()
            .copied()
            .filter(|e| !matches!(e, Effect::Chirp | Effect::Beep))
            .collect()
    }

    fn overlay(&self) -> Option<Overlay> {
        self.ui.overlay(self.now)
    }
}

fn hold_action(o: Option<Overlay>) -> Option<HoldAction> {
    match o {
        Some(Overlay::Hold { action, .. }) => Some(action),
        _ => None,
    }
}

#[test]
fn short_touch_is_the_next_mode() {
    let mut r = Rig::new(st());
    r.hold(Key::Touch, 200);
    assert_eq!(r.actions(), [Effect::NextMode]);
    assert_eq!(r.overlay(), Some(Overlay::Mode(ModeView::Sleep)));
}

#[test]
fn touch_held_three_seconds_switches_power() {
    let mut r = Rig::new(st());
    r.edge(Key::Touch, true);
    r.wait(1_500);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::PowerOff));
    r.wait(1_500);
    r.edge(Key::Touch, false);
    assert_eq!(r.actions(), [Effect::SetPower(false)]);

    let mut off = st();
    off.powered = false;
    let mut r = Rig::new(off);
    r.edge(Key::Touch, true);
    r.wait(2_000);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::PowerOn));
    r.wait(1_000);
    r.edge(Key::Touch, false);
    assert_eq!(r.actions(), [Effect::SetPower(true)]);
}

#[test]
fn touch_released_before_the_ring_fills_is_cancelled() {
    let mut r = Rig::new(st());
    r.hold(Key::Touch, 2_000);
    assert!(r.actions().is_empty());
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::Cancelled)));
}

#[test]
fn short_back_is_the_next_brightness() {
    let mut r = Rig::new(st());
    r.hold(Key::Back, 100);
    assert_eq!(r.actions(), [Effect::NextBrightness]);
    assert_eq!(r.overlay(), Some(Overlay::Brightness(BrightnessView::Dim)));
}

#[test]
fn back_held_three_to_six_seconds_switches_sound() {
    let mut r = Rig::new(st());
    r.edge(Key::Back, true);
    r.wait(2_000);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::Sound(false)));
    r.wait(2_000);
    r.edge(Key::Back, false);
    assert_eq!(r.actions(), [Effect::SetSound(false)]);
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::Sound { on: false })));
}

#[test]
fn back_held_six_to_ten_seconds_asks_for_the_code_with_the_extensions_only() {
    let mut r = Rig::new(st());
    r.edge(Key::Back, true);
    r.wait(7_000);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::MatterCode));
    r.edge(Key::Back, false);
    assert_eq!(r.actions(), [Effect::MatterCode]);

    // MIIO: the step is absent and the release changes brightness, as v17.
    let mut miio = st();
    miio.matter = false;
    let mut r = Rig::new(miio);
    r.edge(Key::Back, true);
    r.wait(4_000);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::Sound(false)));
    r.wait(3_000);
    assert_eq!(hold_action(r.overlay()), None);
    r.edge(Key::Back, false);
    assert_eq!(r.actions(), [Effect::NextBrightness]);
}

#[test]
fn back_held_past_ten_seconds_is_cancelled() {
    let mut r = Rig::new(st());
    r.edge(Key::Back, true);
    r.wait(10_500);
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::Cancelled)));
    r.edge(Key::Back, false);
    assert!(r.actions().is_empty());
}

#[test]
fn both_keys_five_seconds_then_release_is_pairing() {
    let mut r = Rig::new(st());
    r.edge(Key::Touch, true);
    r.wait(200);
    r.edge(Key::Back, true);
    r.wait(3_000);
    assert_eq!(
        hold_action(r.overlay()),
        Some(HoldAction::Pairing { unlock: false })
    );
    assert!(!r.effects.contains(&Effect::Beep));
    r.wait(3_000);
    assert_eq!(r.effects.iter().filter(|e| **e == Effect::Beep).count(), 1);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::FactoryReset));
    match r.overlay() {
        Some(Overlay::Hold { countdown, .. }) => assert_eq!(countdown, Some(9)),
        other => panic!("{other:?}"),
    }
    r.edge(Key::Touch, false);
    r.edge(Key::Back, false);
    assert_eq!(r.actions(), [Effect::Pairing { unlock: false }]);

    let mut miio = st();
    (miio.matter, miio.original) = (false, true);
    let mut r = Rig::new(miio);
    r.both(6_000);
    assert_eq!(r.actions(), [Effect::NetworkReset { unlock: false }]);
}

#[test]
fn an_unknown_companion_gets_nothing_before_the_factory_reset() {
    let mut unknown = st();
    unknown.matter = false;
    let mut r = Rig::new(unknown);
    r.edge(Key::Touch, true);
    r.edge(Key::Back, true);
    r.wait(3_000);
    match r.overlay() {
        Some(Overlay::Hold {
            action, countdown, ..
        }) => assert_eq!((action, countdown), (HoldAction::FactoryReset, Some(12))),
        other => panic!("{other:?}"),
    }
    r.wait(3_000);
    r.edge(Key::Touch, false);
    r.edge(Key::Back, false);
    assert!(r.actions().is_empty());
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::Cancelled)));

    // The lock comes off, and the ring says so.
    unknown.child_lock = true;
    let mut r = Rig::new(unknown);
    r.edge(Key::Touch, true);
    r.edge(Key::Back, true);
    r.wait(3_000);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::Lock(false)));
    r.wait(3_000);
    r.edge(Key::Touch, false);
    r.edge(Key::Back, false);
    assert_eq!(r.actions(), [Effect::Unlock]);
}

#[test]
fn both_keys_released_before_five_seconds_are_cancelled() {
    let mut r = Rig::new(st());
    r.both(3_000);
    assert!(r.actions().is_empty());
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::Cancelled)));
}

#[test]
fn with_the_child_lock_the_combination_also_unlocks() {
    let mut locked = st();
    locked.child_lock = true;
    let mut r = Rig::new(locked);
    r.edge(Key::Back, true);
    r.wait(200);
    r.edge(Key::Touch, true);
    r.wait(2_000);
    assert_eq!(
        hold_action(r.overlay()),
        Some(HoldAction::Pairing { unlock: true })
    );
    r.wait(4_000);
    r.edge(Key::Back, false);
    r.edge(Key::Touch, false);
    assert_eq!(r.actions(), [Effect::Pairing { unlock: true }]);
}

#[test]
fn both_keys_fifteen_seconds_is_a_factory_reset_without_release() {
    let mut r = Rig::new(st());
    r.edge(Key::Touch, true);
    r.edge(Key::Back, true);
    r.wait(15_000);
    assert_eq!(r.actions(), [Effect::FactoryReset]);
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::Resetting)));
    r.wait(2_000);
    r.edge(Key::Touch, false);
    r.edge(Key::Back, false);
    assert_eq!(r.actions(), [Effect::FactoryReset], "release adds nothing");
}

#[test]
fn door_open_back_five_seconds_then_a_tap_resets_the_filter() {
    let mut door = st();
    door.door_open = true;
    let mut r = Rig::new(door);
    r.edge(Key::Back, true);
    r.wait(3_000);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::ResetFilter));
    r.wait(2_000);
    r.edge(Key::Back, false);
    assert_eq!(
        r.overlay(),
        Some(Overlay::Confirm {
            action: ConfirmAction::ResetFilter,
            steps: purifier_ui::ring::STEPS
        })
    );
    assert!(r.actions().is_empty());
    r.wait(2_000);
    r.hold(Key::Touch, 100);
    assert_eq!(r.actions(), [Effect::ResetFilter]);
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::FilterLife(100))));
    assert!(!r.panel.busy());
}

#[test]
fn a_confirmation_without_a_tap_is_cancelled() {
    let mut door = st();
    door.door_open = true;
    let mut r = Rig::new(door);
    r.hold(Key::Back, 5_000);
    r.wait(5_000);
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::Cancelled)));
    r.hold(Key::Touch, 100);
    assert!(r.actions().is_empty());
}

#[test]
fn a_back_press_in_the_confirmation_cancels_it() {
    let mut door = st();
    door.door_open = true;
    let mut r = Rig::new(door);
    r.hold(Key::Back, 5_000);
    r.hold(Key::Back, 100);
    assert!(r.actions().is_empty());
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::Cancelled)));
}

#[test]
fn fault_touch_three_seconds_then_a_tap_restarts_the_fan() {
    let mut fault = st();
    fault.fault = Some(1);
    fault.child_lock = true;
    let mut r = Rig::new(fault);
    r.edge(Key::Touch, true);
    r.wait(2_000);
    assert_eq!(hold_action(r.overlay()), Some(HoldAction::RestartFan));
    r.wait(1_000);
    r.edge(Key::Touch, false);
    assert!(matches!(
        r.overlay(),
        Some(Overlay::Confirm {
            action: ConfirmAction::RestartFan,
            ..
        })
    ));
    assert!(r.actions().is_empty());
    r.edge(Key::Touch, true);
    assert_eq!(r.actions(), [Effect::RestartFan]);
    r.edge(Key::Touch, false);
    assert_eq!(r.actions(), [Effect::RestartFan]);
}

#[test]
fn restart_requires_a_touch_strictly_before_confirmation_expires() {
    // No intervening tick. The edge handler must enforce the deadline itself.
    for (delay_ms, key, expected) in [
        (4_999, Key::Touch, Some(Effect::RestartFan)),
        (5_000, Key::Touch, None),
        (4_999, Key::Back, None),
    ] {
        let mut fault = st();
        fault.fault = Some(1);
        let mut r = Rig::new(fault);
        r.hold(Key::Touch, 3_000);
        r.now += delay_ms;
        r.edge(key, true);
        assert_eq!(r.actions(), expected.as_slice(), "{delay_ms} ms, {key:?}");
    }
}

#[test]
fn a_fault_or_an_open_door_refuses_everything_else() {
    let mut fault = st();
    fault.fault = Some(1);
    let mut r = Rig::new(fault);
    r.hold(Key::Touch, 100);
    r.hold(Key::Back, 100);
    r.hold(Key::Back, 4_000);
    r.both(6_000);
    assert!(r.actions().is_empty());

    let mut door = st();
    door.door_open = true;
    let mut r = Rig::new(door);
    r.hold(Key::Touch, 100);
    r.hold(Key::Touch, 4_000);
    r.hold(Key::Back, 100);
    r.both(6_000);
    assert!(r.actions().is_empty());
}

#[test]
fn the_child_lock_refuses_single_keys_with_a_notice() {
    let mut locked = st();
    locked.child_lock = true;
    let mut r = Rig::new(locked);
    r.hold(Key::Touch, 100);
    assert_eq!(r.overlay(), Some(Overlay::Note(Note::ChildLock)));
    r.wait(3_000);
    r.hold(Key::Touch, 4_000);
    r.hold(Key::Back, 100);
    r.hold(Key::Back, 4_000);
    // Only the short touch is reported, as the stock child-lock trigger (MIIO event 8:1).
    assert_eq!(r.actions(), [Effect::LockedTouch]);
}

#[test]
fn a_touch_on_a_dark_screen_only_wakes_it() {
    let mut r = Rig::new(st());
    r.now = T0 + 6 * 60_000; // idle-dimmed
    r.hold(Key::Touch, 100);
    assert!(r.actions().is_empty());
    r.hold(Key::Touch, 100);
    assert_eq!(r.actions(), [Effect::NextMode]);
}

#[test]
fn a_tap_closes_a_notice_and_turns_the_pairing_page() {
    let mut r = Rig::new(st());
    r.ui.show(Overlay::Note(Note::Sound { on: true }), r.now);
    r.hold(Key::Touch, 100);
    assert!(r.actions().is_empty());
    assert_eq!(r.overlay(), None);

    r.ui.show_qr("MT:Y.K9042C00KA0648G00", "34970112332", 300, r.now)
        .unwrap();
    r.hold(Key::Touch, 100);
    assert!(r.actions().is_empty());
}

#[test]
fn powered_off_a_short_touch_does_nothing() {
    let mut off = st();
    off.powered = false;
    let mut r = Rig::new(off);
    r.hold(Key::Touch, 100);
    assert!(r.actions().is_empty());
}

#[test]
fn an_update_ignores_every_input() {
    let mut up = st();
    up.update = Some(None);
    let mut r = Rig::new(up);
    r.hold(Key::Touch, 100);
    r.hold(Key::Touch, 4_000);
    r.both(16_000);
    assert!(r.effects.is_empty());
}

#[test]
fn every_press_chirps_and_the_keys_keep_their_numbers() {
    let mut r = Rig::new(st());
    r.hold(Key::Back, 4_000);
    assert_eq!(r.effects.first(), Some(&Effect::Chirp));
    assert_eq!(Key::Touch.id(), 0);
    assert_eq!(Key::Back.id(), 1);
}

#[test]
fn touch_power_cutoff_is_three_seconds_on_release() {
    for (held, expected) in [
        (2_000, vec![]),
        (2_999, vec![]),
        (3_000, vec![Effect::SetPower(false)]),
    ] {
        let mut rig = Rig::new(st());
        rig.hold(Key::Touch, held);
        assert_eq!(rig.actions(), expected);
    }
}

#[test]
fn next_mode_preview_uses_the_renderers_profile() {
    let mut rig = Rig::new(st());
    rig.st.mode = ModeView::Sleep;
    rig.ui = Ui::with_profile(purifier_ui::Profile::new(false, &purifier_ui::art::SMARTMI));
    rig.ui.input(T0);
    rig.hold(Key::Touch, 100);
    assert_eq!(rig.actions(), [Effect::NextMode]);
    assert_eq!(rig.overlay(), Some(Overlay::Mode(ModeView::Favorite(0))));
}

#[test]
fn missing_transport_does_not_block_keys_or_duplicate_actions() {
    use drv_ssd1327::{Interface, Ssd1327};
    use embassy_futures::block_on;
    use purifier_ui::panel::ProductPanel;
    use purifier_ui::panel::Screen;

    struct Absent(usize);
    impl Interface for Absent {
        type Error = ();
        async fn command(&mut self, _: &[u8]) -> Result<(), ()> {
            self.0 += 1;
            Err(())
        }
        async fn data(&mut self, _: &[u8]) -> Result<(), ()> {
            panic!("a failed init cannot transfer a frame")
        }
    }
    let mut panel = Ssd1327::new(Absent(0));
    let mut input = Controls::new(&purifier_profiles::wire::MB3);
    let mut screen = Screen::new();
    let mut state = ProductPanel::new(&purifier_profiles::wire::MB3);
    let mut effects = Vec::new();
    let st = st();
    state.ui().input(T0);
    // The failed transport observes only three init attempts. Press duration
    // comes from the source timestamps, including a queued release.
    for (delta, edges, failed) in [
        (0, vec![], true),
        (150, vec![(20, true), (120, false)], false),
        (1000, vec![(200, true)], true),
        (1100, vec![], false),
        (3300, vec![(3200, false)], true),
        (3500, vec![], false),
    ] {
        for (at, down) in edges {
            effects.extend(
                input
                    .sample(T0 + at, Input::Edge(Key::Touch, down), &st, state.ui())
                    .iter(),
            );
        }
        effects.extend(
            input
                .sample(T0 + delta, Input::Tick, &st, state.ui())
                .iter(),
        );
        let result = block_on(screen.tick(&mut panel, &mut state.snapshot(st), || T0 + delta));
        assert_eq!(result.is_err(), failed);
    }
    assert_eq!(panel.interface().0, 3);
    effects.retain(|e| !matches!(e, Effect::Chirp | Effect::Beep));
    assert_eq!(effects, [Effect::NextMode, Effect::SetPower(false)]);
}
