//! Pairing and resets by held keys on the Elite, 4, 4 Pro and Smartmi, by the kind of host, and the
//! ring that says what comes.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod product;

use link_service::HostLink;
use product::{KeyRig, panel, settings};
use purifier_core::Request;
use purifier_profiles::Model;
use purifier_profiles::wire::Product;
const MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
const MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
const VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
const ZA1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Za1.expect_buffered());
use purifier_ui::panel::{Controls, Effect, Input, status};
use purifier_ui::{
    HoldAction, Overlay,
    screens::{BrightnessView, ModeView},
};

#[test]
fn a_hold_shows_its_ring_from_one_second_until_the_key_is_up() {
    for (product, pairing) in [(&MEB1, 8), (&MB5, 4), (&VB4, 4)] {
        let (_, mut ctl) = product::session(product, settings());
        let mut keys = KeyRig::new(product);
        keys.sample(0, 0, &mut ctl);
        for (from, key, action) in [
            (1_000, 2, HoldAction::Lock(true)),
            (10_000, pairing, HoldAction::Pairing { unlock: false }),
        ] {
            keys.sample(from, key, &mut ctl);
            for (after, ring) in [(999, None), (1_000, Some(73)), (3_500, Some(256))] {
                let now = from + after;
                assert_eq!(keys.sample(now, key, &mut ctl), None);
                let shown = keys.panel.ui().overlay(now).map(|o| match o {
                    Overlay::Hold {
                        action: a, steps, ..
                    } => {
                        assert_eq!(a, action);
                        steps
                    }
                    other => panic!("{other:?}"),
                });
                assert_eq!(shown, ring, "{after}");
            }
            // Elite's tap window ended at 500 ms. A fourth-generation key
            // released before the hold threshold is still an ordinary tap.
            let (action, overlay) = if pairing == 8 {
                (None, None)
            } else if key == 2 {
                (Some(Effect::NextMode), Some(Overlay::Mode(ModeView::Sleep)))
            } else {
                (
                    Some(Effect::NextBrightness),
                    Some(Overlay::Brightness(BrightnessView::Dim)),
                )
            };
            assert_eq!(keys.sample(from + 3_600, 0, &mut ctl), action);
            assert_eq!(keys.panel.ui().overlay(from + 3_600), overlay);
            assert!(!ctl.settings().child_lock);
        }
        // The power key has no hold, and the child lock blocks pairing.
        keys.sample(20_000, 1, &mut ctl);
        assert_eq!(keys.sample(23_000, 1, &mut ctl), None);
        assert_eq!(keys.panel.ui().overlay(23_000), None);
        keys.sample(23_000, 0, &mut ctl);
        ctl.apply(Request::SetChildLock(true)).unwrap();
        keys.sample(30_000, pairing, &mut ctl);
        assert_eq!(keys.sample(33_000, pairing, &mut ctl), None);
        assert_eq!(keys.panel.ui().overlay(33_000), None);
    }
}

/// Identity lines answered, then every poll with `down none` until `end`.
fn serve(
    link: &mut HostLink,
    ctl: &mut purifier_core::Controller,
    from: u64,
    end: u64,
) -> Vec<String> {
    let mut lines = Vec::new();
    for now in (from..end).step_by(50) {
        let mut out = [0; link_service::LINE_OUT];
        let snap = link_service::Snapshot::default();
        if let Some(line) = link.poll_tx(now, ctl.settings(), snap, &mut out) {
            let line = String::from_utf8_lossy(line).trim_end().to_owned();
            let answer: &[u8] = if line == "get_down" {
                b"down none\r"
            } else {
                b"ok\r"
            };
            link.on_bytes(now, answer, ctl);
            if line != "get_down" {
                lines.push(line);
            }
        }
    }
    lines
}

/// The next poll is answered with a read of 91:1.
fn probe(link: &mut HostLink, ctl: &mut purifier_core::Controller, from: u64) {
    for now in (from..from + 1_000).step_by(50) {
        let mut out = [0; link_service::LINE_OUT];
        let snap = link_service::Snapshot::default();
        match link.poll_tx(now, ctl.settings(), snap, &mut out) {
            Some(b"get_down\r") => {
                link.on_bytes(now, b"down get_properties 91 1\r", ctl);
                assert!(!link.extended());
                assert_eq!(
                    link.poll_tx(now, ctl.settings(), snap, &mut out),
                    Some(&b"result 91 1 0 1\r"[..])
                );
                return link.on_bytes(now, b"ok\r", ctl);
            }
            Some(_) => link.on_bytes(now, b"ok\r", ctl),
            None => {}
        }
    }
    panic!("no poll");
}

#[test]
fn the_rear_key_resets_the_network_of_an_original_host_only() {
    for (product, key) in [(&MEB1, 8), (&MB5, 4), (&VB4, 4)] {
        let hold = |link: &mut HostLink, ctl: &mut purifier_core::Controller, at: u64| {
            let mut panel = panel(product);
            panel.input(at, Input::Mask(Some(0)), ctl, link, false, false);
            panel.input(at, Input::Mask(Some(key)), ctl, link, false, false);
            serve(link, ctl, at, at + 7_000);
            panel.input(at + 6_999, Input::Mask(Some(key)), ctl, link, false, false);
            let ring = panel.ui().overlay(at + 6_999);
            let effects = panel.input(at + 7_001, Input::Mask(Some(key)), ctl, link, false, false);
            assert_eq!(effects.iter().collect::<Vec<_>>(), [Effect::PairingKey]);
            let lines = serve(link, ctl, at + 7_050, at + 9_000);
            (ring, lines.iter().filter(|l| *l == "restore").count())
        };
        let reset = |ring| {
            matches!(
                ring,
                Some(Overlay::Hold {
                    action: HoldAction::NetworkReset { .. },
                    ..
                })
            )
        };
        let new = || product::session(product, settings());

        // An original host, but not in the first half minute.
        let (mut link, mut ctl) = new();
        serve(&mut link, &mut ctl, 0, 10_000);
        let (ring, sent) = hold(&mut link, &mut ctl, 10_000);
        assert!(!reset(ring) && sent == 0);
        serve(&mut link, &mut ctl, 19_000, 40_000);
        let (ring, sent) = hold(&mut link, &mut ctl, 40_000);
        assert!(reset(ring) && sent == 1);

        // Ours: it has read 91:1. Not even when it has been quiet and is back.
        let (mut link, mut ctl) = new();
        serve(&mut link, &mut ctl, 0, 5_000);
        probe(&mut link, &mut ctl, 5_000);
        assert!(link.extended());
        serve(&mut link, &mut ctl, 6_000, 40_000);
        assert_eq!(hold(&mut link, &mut ctl, 40_000).1, 0);
        serve(&mut link, &mut ctl, 60_000, 100_000);
        assert!(!link.extended());
        let (ring, sent) = hold(&mut link, &mut ctl, 100_000);
        assert!(!reset(ring) && sent == 0);

        // Ours in place of an original one, before it has read 91:1.
        let (mut link, mut ctl) = new();
        serve(&mut link, &mut ctl, 0, 50_000);
        assert!(link.is_original_host(50_000));
        serve(&mut link, &mut ctl, 53_000, 54_000);
        let (ring, sent) = hold(&mut link, &mut ctl, 54_000);
        assert!(!reset(ring) && sent == 0);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    Unknown,
    Extended,
    Original,
}

/// Hold a pair of keys for `ms`, one key 100 ms ahead of the other. What came of it.
fn hold_pair(
    product: &'static Product,
    host: Host,
    locked: bool,
    ms: u64,
) -> (Option<Effect>, bool) {
    let pair = if product.wire.model == MEB1.wire.model {
        6
    } else {
        3
    };
    let first = pair & !(pair - 1);
    let mut initial = settings();
    initial.child_lock = locked;
    let (_, mut ctl) = product::session(product, initial);
    let mut keys = Controls::new(product);
    let mut panel = panel(product);
    let mut effects = Vec::new();
    let mut sample = |now, mask| {
        let mut st = status(ctl.settings());
        st.matter = host == Host::Extended;
        st.original = host == Host::Original;
        for effect in keys
            .sample(now, Input::Mask(Some(mask)), &st, panel.ui())
            .iter()
        {
            effect.apply(&mut ctl).unwrap();
            if effect != Effect::Chirp {
                effects.push(effect);
            }
        }
    };
    sample(0, 0);
    sample(10, first);
    for at in (110..=110 + ms).step_by(10) {
        sample(at, pair);
    }
    // They go up one after the other, and nothing more happens.
    sample(120 + ms, first);
    sample(130 + ms, 0);
    assert!(effects.len() <= 1, "{effects:?}");
    (effects.pop(), ctl.settings().child_lock)
}

#[test]
fn two_keys_pair_with_our_companion_and_reset_with_an_original_one() {
    for (product, short) in [(&MEB1, 9900), (&MB5, 6600), (&VB4, 6600), (&ZA1, 6100)] {
        let elite = short == 9900;
        for host in [Host::Unknown, Host::Extended, Host::Original] {
            assert_eq!(hold_pair(product, host, false, short - 100).0, None);
            let early = match host {
                Host::Unknown => None,
                Host::Extended => Some(Effect::Pairing { unlock: false }),
                Host::Original => Some(Effect::FactoryReset),
            };
            assert_eq!(hold_pair(product, host, false, short).0, early);
            assert_eq!(hold_pair(product, host, false, 14_900).0, early);
            let full = hold_pair(product, host, false, 15_000).0;
            assert_eq!(full, Some(Effect::FactoryReset));
            // The lock keeps the Elite from it. Elsewhere it comes off to pair.
            let (effect, locked) = hold_pair(product, host, true, 15_000);
            let expected = if elite {
                Effect::LockedTouch
            } else {
                Effect::FactoryReset
            };
            assert_eq!((effect, locked), (Some(expected), true));
        }
        let (effect, locked) = hold_pair(product, Host::Extended, true, short);
        let expected = if elite {
            Effect::LockedTouch
        } else {
            Effect::Pairing { unlock: true }
        };
        assert_eq!((effect, locked), (Some(expected), elite));
    }
}

#[test]
fn the_ring_of_two_keys_says_what_comes() {
    let shown = |host, at| {
        let mut st = status(settings());
        st.matter = host == Host::Extended;
        st.original = host == Host::Original;
        let mut keys = Controls::new(&VB4);
        let mut panel = panel(&VB4);
        for (now, mask) in [(0, 0), (0, 3), (at, 3)] {
            keys.sample(now, Input::Mask(Some(mask)), &st, panel.ui());
        }
        panel.ui().overlay(at).map(|o| match o {
            Overlay::Hold {
                action, countdown, ..
            } => (action, countdown),
            other => panic!("{other:?}"),
        })
    };
    let pairing = Some((HoldAction::Pairing { unlock: false }, None));
    let reset = |seconds| Some((HoldAction::FactoryReset, Some(seconds)));
    assert_eq!(shown(Host::Extended, 900), None);
    assert_eq!(shown(Host::Extended, 6000), pairing);
    assert_eq!(shown(Host::Extended, 7000), reset(8));
    assert_eq!(shown(Host::Original, 5600), reset(1));
    assert_eq!(shown(Host::Unknown, 2000), reset(13));
}

#[test]
fn a_motor_fault_needs_a_full_hold_and_a_fresh_local_confirmation() {
    for (profile, mode_key) in [(&MEB1, 2), (&MB5, 2), (&VB4, 2), (&ZA1, 1)] {
        let (_, mut ctl) = product::session(profile, settings());
        let mut keys = KeyRig::new(profile);
        keys.fault = true;
        keys.sample(0, 0, &mut ctl);
        for start in [100, 10_000] {
            assert_eq!(keys.sample(start, mode_key, &mut ctl), None);
            assert_eq!(keys.sample(start + 3000, mode_key, &mut ctl), None);
            assert!(matches!(
                keys.panel.ui().overlay(start + 3000),
                Some(Overlay::Hold {
                    action: HoldAction::RestartFan,
                    ..
                })
            ));
            assert_eq!(keys.sample(start + 3100, 0, &mut ctl), None);
            assert!(matches!(
                keys.panel.ui().overlay(start + 3100),
                Some(Overlay::Confirm {
                    action: purifier_ui::ConfirmAction::RestartFan,
                    ..
                })
            ));
            if start == 100 {
                // A tap after expiry cannot confirm.
                assert_eq!(keys.sample(start + 8100, mode_key, &mut ctl), None);
                keys.sample(start + 8200, 0, &mut ctl);
            } else {
                assert_eq!(
                    keys.sample(start + 3300, mode_key, &mut ctl),
                    Some(Effect::RestartFan)
                );
                assert_eq!(keys.sample(start + 3400, 0, &mut ctl), None);
            }
        }
    }
}
