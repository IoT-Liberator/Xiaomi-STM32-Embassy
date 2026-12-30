//! Preserve an in-use tag across the application's update request and reset.
//! CortexSim restarts the packed application. No OEM loader runs between boots.

use crate::harness::{
    profile::expected,
    unit::{both, MiioLink, Slot, Transfer, Unit},
};
use cortexsim_purifier::devices::Clrc663;
use std::{cell::RefCell, rc::Rc};

pub(super) struct UsedFilter {
    reader: Rc<RefCell<Clrc663>>,
    id: &'static str,
    hours: u32,
    reads: u64,
}

impl UsedFilter {
    /// Each fixture has 77% left. An extra partial hour catches a rewrite
    /// that would preserve the displayed percentage but discard seconds.
    pub(super) fn fit(id: &'static str, reader: Rc<RefCell<Clrc663>>) -> Self {
        let hours = match id {
            "mb3" | "za1" => 805,
            "meb1" => 1900,
            "mb5" | "vb4" => 1650,
            _ => unreachable!(),
        };
        let filter = Self {
            reader,
            id,
            hours,
            reads: 0,
        };
        filter
            .reader
            .borrow_mut()
            .tag
            .as_mut()
            .unwrap()
            .set_word(8, filter.seconds());
        filter
    }

    fn seconds(&self) -> u32 {
        self.hours * 3600 + 123
    }

    pub(super) fn check(&mut self, host: &mut impl MiioLink) {
        let id = self.id;
        let ids = expected(id).ids();
        assert_eq!(host.get(ids.life.0, ids.life.1), "77");
        assert_eq!(host.get(ids.hours.0, ids.hours.1), self.hours.to_string());
        if matches!(id, "mb5" | "vb4") {
            assert_eq!(host.get(4, 4), "222");
        }
        let reader = self.reader.borrow();
        let tag = reader.tag.as_ref().unwrap();
        assert!(
            tag.reads > self.reads,
            "the running image never reread the tag"
        );
        self.reads = tag.reads;
        assert_eq!(tag.word(8), self.seconds());
        assert!(
            tag.writes.is_empty(),
            "unexpected filter write during update"
        );
    }
}

/// The slot flag and page mark paths reset into the loader. The Elite
/// receiver checks the same invariant around a complete XMODEM transfer.
pub fn filter_use_survives_update_handover() {
    let mut unit = Unit::fresh();
    let id = unit.id;
    let reader = match &unit.board {
        Slot(s) => s.b.rfid.clone(),
        Transfer(s) => s.b.rfid.clone().unwrap(),
    };
    let mut filter = UsedFilter::fit(id, reader);
    unit.run(8000);
    for (s, p, value) in unit.favorite_run() {
        unit.change(s, p, value);
    }
    unit.run(4000);
    assert!(unit.clock() > 0);
    filter.check(&mut unit);
    unit.host().queue.push_back("down update_fw".into());
    unit.run(3500);
    assert_eq!(unit.resets(), 1);
    assert_eq!(both!(unit, b => b.reset_log[0].1), "SYSRESETREQ");
    unit.run(8000);
    filter.check(&mut unit);
    assert_eq!(unit.resets(), 1);
}
