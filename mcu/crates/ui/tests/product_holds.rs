//! Pairing and resets by held keys on the Elite, 4, 4 Pro and Smartmi, by the kind of host, and the
//! ring that says what comes.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod product;

use link_service::HostLink;
use product::{panel, settings};
use purifier_core::Request;
use purifier_profiles::wire::{MB5, MEB1, Product, VB4, ZA1};
use purifier_ui::panel::{Controls, Effect, HeldKey, Host};
use purifier_ui::{HoldAction, Overlay};

#[test]
fn a_hold_shows_its_ring_from_one_second_until_the_key_is_up() {
    for (product, pairing) in [(&MEB1, 8), (&MB5, 4), (&VB4, 4)] {
        let (link, mut ctl) = product::session(product, settings());
        let mut keys = Controls::new(product);
        let mut panel = panel(product);
        keys.sample(0, 0, &mut ctl);
        for (from, key, action) in [
            (1_000, 2, HoldAction::Lock(true)),
            (10_000, pairing, HoldAction::Pairing { unlock: false }),
        ] {
            keys.sample(from, key, &mut ctl);
            for (after, ring) in [(999, None), (1_000, Some(73)), (3_500, Some(256))] {
                let now = from + after;
                assert_eq!(keys.sample(now, key, &mut ctl), None);
                panel.holding(now, keys.held(now, ctl.settings()), &link);
                let shown = panel.ui().overlay(now).map(|o| match o {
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
            // Released before its time: no action for the lock, and no ring.
            keys.sample(from + 3_600, 0, &mut ctl);
            panel.holding(from + 3_600, keys.held(from + 3_600, ctl.settings()), &link);
            assert_eq!(panel.ui().overlay(from + 3_600), None);
        }
        // The power key has no hold, and the child lock blocks pairing.
        keys.sample(20_000, 1, &mut ctl);
        assert_eq!(keys.held(23_000, ctl.settings()), None);
        keys.sample(23_000, 0, &mut ctl);
        ctl.apply(Request::SetChildLock(true)).unwrap();
        keys.sample(30_000, pairing, &mut ctl);
        assert_eq!(keys.held(33_000, ctl.settings()), None);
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
                return link.on_bytes(now, b"down get_properties 91 1\r", ctl);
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
            let (mut keys, mut panel) = (Controls::new(product), panel(product));
            keys.sample(at, 0, ctl);
            keys.sample(at, key, ctl);
            serve(link, ctl, at, at + 7_000);
            panel.holding(at + 7_000, keys.held(at + 7_000, ctl.settings()), link);
            let ring = panel.ui().overlay(at + 7_000);
            let effect = keys.sample(at + 7_001, key, ctl).unwrap();
            assert_eq!(effect, Effect::Pairing);
            panel.feedback(at + 7_001, effect, link);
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
    keys.set_host(host);
    keys.sample(0, 0, &mut ctl);
    keys.sample(10, first, &mut ctl);
    let mut effects = Vec::new();
    for at in (110..=110 + ms).step_by(10) {
        effects.extend(keys.sample(at, pair, &mut ctl));
    }
    // They go up one after the other, and nothing more happens.
    effects.extend(keys.sample(120 + ms, first, &mut ctl));
    effects.extend(keys.sample(130 + ms, 0, &mut ctl));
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
                Host::Extended => Some(Effect::Pairing),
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
            Effect::Pairing
        };
        assert_eq!((effect, locked), (Some(expected), elite));
    }
}

#[test]
fn the_ring_of_two_keys_says_what_comes() {
    let shown = |host, at| {
        let (_, mut ctl) = product::session(&VB4, settings());
        let mut keys = Controls::new(&VB4);
        keys.set_host(host);
        keys.sample(0, 0, &mut ctl);
        keys.sample(0, 3, &mut ctl);
        keys.held(at, ctl.settings()).map(|h| h.action)
    };
    let pairing = Some(HeldKey::Pairing { unlock: false });
    let reset = |seconds| Some(HeldKey::FactoryReset { seconds });
    assert_eq!(shown(Host::Extended, 900), None);
    assert_eq!(shown(Host::Extended, 6000), pairing);
    assert_eq!(shown(Host::Extended, 7000), reset(8));
    assert_eq!(shown(Host::Original, 5600), reset(1));
    assert_eq!(shown(Host::Unknown, 2000), reset(13));
}

#[test]
fn a_motor_fault_needs_a_full_hold_and_a_fresh_local_confirmation() {
    for (profile, mode_key) in [(&MEB1, 2), (&MB5, 2), (&VB4, 2), (&ZA1, 1)] {
        let (link, mut ctl) = product::session(profile, settings());
        let mut panel = panel(profile);
        let mut keys = Controls::new(profile);
        keys.set_fault(true);
        keys.sample(0, 0, &mut ctl);
        for start in [100, 10_000] {
            assert_eq!(keys.sample(start, mode_key, &mut ctl), None);
            assert_eq!(keys.sample(start + 3000, mode_key, &mut ctl), None);
            let held = keys.held(start + 3000, ctl.settings());
            assert_eq!(held.unwrap().action, HeldKey::RestartFan);
            assert_eq!(keys.sample(start + 3100, 0, &mut ctl), None);
            let hold = keys.held(start + 3100, ctl.settings());
            panel.holding(start + 3100, hold, &link);
            assert!(matches!(
                panel.ui().overlay(start + 3100),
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
