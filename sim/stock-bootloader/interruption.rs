//! Cut power after a specified flash operation, then start with the flash
//! bytes already committed and a fresh CPU, RAM, peripheral set and host.
use super::{host::Host, image::*, machine::*};
use std::collections::BTreeSet;

fn points(total: usize) -> BTreeSet<usize> {
    (1..=5)
        .chain(total - 3..=total)
        .chain((1..=6).map(|i| i * total / 7))
        .collect()
}
fn cut(m: &mut Machine, n: usize) {
    m.cut = Some(n);
    assert_eq!(m.run(), Exit::Cut, "after operation {n}");
    m.host = Host::silent();
    m.reboot(false);
}
fn transfer(boot: &[u8]) {
    let start = || {
        Machine::new(
            boot,
            1,
            &primary_slot(),
            &primary_slot(),
            Host::offer(staging_slot()),
        )
    };
    let mut reference = start();
    assert_eq!(reference.run(), Exit::Reset);
    let total = reference.changes.operations.len();
    assert_eq!(total, staging_slot().len() + 6);
    for n in points(total) {
        let mut m = start();
        cut(&mut m, n);
        assert_eq!(
            m.follow().last().unwrap().0,
            Exit::Entry,
            "after operation {n}"
        );
        let expected = if n >= total - 2 {
            staging_slot()
        } else {
            primary_slot()
        };
        assert!(m.matches(PRIMARY, &expected), "after operation {n}");
        if n < total {
            assert_eq!(m.host.polls.len(), 100, "after operation {n}")
        }
    }
}
fn copy(boot: &[u8]) {
    let start = || Machine::new(boot, 0, &primary_slot(), &staging_slot(), Host::silent());
    let mut reference = start();
    assert_eq!(reference.run(), Exit::Entry);
    let total = reference.changes.operations.len();
    assert_eq!(total, staging_slot().len() + 3);
    for n in points(total) {
        let mut m = start();
        cut(&mut m, n);
        let history = m.follow();
        assert_eq!(
            history.last().unwrap().0,
            Exit::Entry,
            "after operation {n}"
        );
        assert!(
            history.len() <= 2 && m.matches(PRIMARY, &staging_slot()),
            "after operation {n}"
        );
    }
}
fn erase(boot: &[u8]) {
    for n in 1..=3 {
        let mut m = Machine::new(
            boot,
            0,
            &corrupt(primary_slot()),
            &primary_slot(),
            Host::silent(),
        );
        cut(&mut m, n);
        assert_eq!(m.follow().last().unwrap().0, Exit::Entry);
        assert!(m.matches(PRIMARY, &primary_slot()));
    }
}
both_loaders! {
    receiving => transfer();
    copying => copy();
    erasing => erase();
}
