//! Reconcile the current tag at a checkpoint and when the host changes use.

use std::{cell::RefCell, rc::Rc};

use cortexsim_purifier::devices::Clrc663;

use super::filter_tag::interrupt_reader;
use crate::harness::{
    miio::write_property,
    unit::{both, MiioLink, Slot, Transfer, Unit},
};

const USE_PAGE: u8 = 8;
const SECONDS_PER_HOUR: u32 = 3600;
const USED_HOURS: u32 = 1650;
const USED_SECONDS: u32 = USED_HOURS * SECONDS_PER_HOUR + 123;

struct Filter {
    unit: Unit,
    reader: Rc<RefCell<Clrc663>>,
}

impl Filter {
    fn start(used: u32) -> Self {
        let unit = Unit::fresh();
        let reader = match &unit.board {
            Slot(s) => s.b.rfid.clone(),
            Transfer(s) => s.b.rfid.clone().unwrap(),
        };
        let mut filter = Self { unit, reader };
        filter.seed_use(used);
        filter.unit.run(8000);
        filter.expect_hours(used / SECONDS_PER_HOUR);
        assert!(filter
            .reader
            .borrow()
            .tag
            .as_ref()
            .unwrap()
            .writes
            .is_empty());
        filter
    }

    /// Alter the use word in the fixture, preserving the selected tag and UID.
    fn seed_use(&self, seconds: u32) {
        self.reader
            .borrow_mut()
            .tag
            .as_mut()
            .unwrap()
            .set_word(usize::from(USE_PAGE), seconds);
    }

    fn reads(&self) -> u64 {
        self.reader.borrow().tag.as_ref().unwrap().reads
    }

    fn stop_fan(&mut self) {
        let (siid, piid) = self.unit.ids().power;
        self.unit.change(siid, piid, "false");
        self.unit.run(1500);
        assert_eq!(self.unit.clock(), 0);
    }

    fn expect_hours(&mut self, hours: u32) {
        let (siid, piid) = self.unit.ids().hours;
        assert_eq!(self.unit.get(siid, piid), hours.to_string());
    }

    fn write_refusal(&self) -> i64 {
        // V17 signals a non-writable property. The mapped dialect signals failure.
        if self.unit.id == "mb3" {
            -4002
        } else {
            -4004
        }
    }

    fn has_reset_action(&self) -> bool {
        matches!(self.unit.id, "mb5" | "vb4")
    }

    fn query_write_range(&mut self) -> String {
        let (siid, piid) = self.unit.expected().set_filter_hours;
        self.unit
            .ask(&format!("down range_get 91 62 {siid} {piid} 1"))
    }

    fn expect_write_refused(&mut self, hours: &str) {
        let (siid, piid) = self.unit.expected().set_filter_hours;
        let range = self.query_write_range();
        let write = self.unit.set(siid, piid, hours);
        let reset = self.unit.ask("down action 4 1");
        let refused = if self.has_reset_action() {
            "result 4 1 -4004"
        } else {
            "result 4 1 -4003"
        };
        assert_eq!(
            (range.trim(), write, reset.trim()),
            ("result 91 62 -4004", self.write_refusal(), refused),
            "an unreadable counter must not authorize SET or reset"
        );
    }

    fn wait_for_use_scan(&mut self, previous_reads: u64, budget_ms: u64) {
        let since = self.unit.now_ms();
        loop {
            let use_read = self.reads() >= previous_reads + 2; // Information pages and use page.
            if use_read && !self.reader.borrow().field_on() {
                return;
            }
            assert!(
                self.unit.now_ms() - since < budget_ms,
                "the reader did not complete a use scan"
            );
            self.unit.run(20);
        }
    }

    fn expect_explicit_use(&mut self, hours: u32, previous_reads: u64, previous_writes: usize) {
        // Cross two account ticks with the old observation already delivered.
        self.unit.run(2000);
        self.expect_hours(hours);
        let reader = self.reader.borrow();
        let tag = reader.tag.as_ref().unwrap();
        let seconds = hours * SECONDS_PER_HOUR;
        assert!(
            tag.reads >= previous_reads + 3,
            "the reader did not read back the explicitly written use"
        );
        assert_eq!(tag.word(usize::from(USE_PAGE)), seconds);
        let writes = &tag.writes[previous_writes..];
        assert!(
            !writes.is_empty()
                && writes.iter().all(|&(page, data)| {
                    page == USE_PAGE && u32::from_le_bytes(data) == seconds
                }),
            "expected only the explicitly requested tag value, got {writes:?}"
        );
    }
}

/// Property reads at high cadence do not advance the tag's usage or
/// change how often the account checkpoints its running time.
pub fn repeated_uart_reads_do_not_accelerate_filter_wear() {
    const SECONDS_BEFORE_NEXT_HOUR: u32 = 60;
    const SEEDED_SECONDS: u32 = SECONDS_PER_HOUR - SECONDS_BEFORE_NEXT_HOUR;
    let mut filter = Filter::start(SEEDED_SECONDS);
    let resets = filter.unit.resets();
    let uid = filter.reader.borrow().tag.as_ref().unwrap().uid();
    for (siid, piid, value) in filter.unit.favorite_run() {
        filter.unit.change(siid, piid, value);
    }
    filter.unit.run(2000);
    for _ in 0..12 {
        assert!(filter.unit.clock() > 0);
        filter.expect_hours(0);
        assert_eq!(filter.unit.get(91, 1), "1");
        filter.unit.run(250);
    }

    // Even the highest wear rate needs half this many running seconds
    // to reach the next reported hour. Include boot and UART waits.
    assert!(filter.unit.now_ms() < u64::from(SECONDS_BEFORE_NEXT_HOUR) * 500);
    assert_eq!(filter.unit.resets(), resets);
    let reader = filter.reader.borrow();
    let tag = reader.tag.as_ref().unwrap();
    assert_eq!(tag.uid(), uid);
    assert_eq!(tag.word(usize::from(USE_PAGE)), SEEDED_SECONDS);
    assert!(
        tag.writes.is_empty(),
        "a checkpoint ran before 300 running seconds"
    );
}

pub fn scheduled_filter_checkpoint_adopts_greater_same_tag_use() {
    let mut filter = Filter::start(0);
    let reads_before = filter.reads();
    // The MCU still has the low value. No door edge, UID change or command
    // authorizes a reduction; the next read is the running-time checkpoint.
    filter.seed_use(USED_SECONDS);
    for (siid, piid, value) in filter.unit.favorite_run() {
        filter.unit.change(siid, piid, value);
    }
    filter.unit.run(2000);
    assert!(filter.unit.clock() > 0);
    filter.unit.run(280_000);
    assert_eq!(
        filter.reads(),
        reads_before,
        "the fixture missed the checkpoint"
    );
    filter.wait_for_use_scan(reads_before, 40_000);

    filter.expect_hours(USED_HOURS);
    {
        let reader = filter.reader.borrow();
        let tag = reader.tag.as_ref().unwrap();
        assert!(tag.word(usize::from(USE_PAGE)) >= USED_SECONDS);
        assert!(
            tag.writes.iter().all(|&(page, data)| {
                page == USE_PAGE && u32::from_le_bytes(data) >= USED_SECONDS
            }),
            "a checkpoint wrote less use than was already on the tag"
        );
    }

    // Closing the same door with the same UID also reconciles without
    // treating a stale tag word as a new filter.
    filter.unit.door(true);
    filter.unit.run(300);
    filter.seed_use(0);
    let reads_before = filter.reads();
    filter.unit.door(false);
    filter.wait_for_use_scan(reads_before, 2500);
    filter.expect_hours(USED_HOURS);
}

pub fn explicit_filter_commands_can_lower_same_tag_use() {
    let mut filter = Filter::start(USED_SECONDS);
    filter.stop_fan();

    // Leave a larger, valid value for the scan that services SET. It is an
    // old observation for this operation, despite arriving after the command.
    filter.seed_use(USED_SECONDS + SECONDS_PER_HOUR);
    let reads_before = filter.reads();
    let (siid, piid) = filter.unit.expected().set_filter_hours;
    filter.unit.change(siid, piid, "12");
    filter.wait_for_use_scan(reads_before, 2500);
    filter.expect_explicit_use(12, reads_before, 0);

    if filter.has_reset_action() {
        filter.seed_use(USED_SECONDS);
        let reads_before = filter.reads();
        let writes_before = filter.reader.borrow().tag.as_ref().unwrap().writes.len();
        assert_eq!(filter.unit.ask("down action 4 1").trim(), "result 4 1 0");
        filter.wait_for_use_scan(reads_before, 2500);
        filter.expect_explicit_use(0, reads_before, writes_before);
    }
}

pub fn explicit_filter_reduction_survives_reader_reset() {
    let mut filter = Filter::start(USED_SECONDS);
    filter.stop_fan();
    let uid = filter.reader.borrow().tag.as_ref().unwrap().uid();
    let (hangs, refused) =
        both!(filter.unit, b => interrupt_reader(&b.mcu.sys, filter.reader.clone()));
    let reset = match &filter.unit.board {
        Slot(_) => (1, 8), // The 3H's CLRC663 reset is PB8.
        Transfer(s) => s.b.product.reader_reset,
    };
    let reads_before = filter.reads();
    let (siid, piid) = filter.unit.expected().set_filter_hours;
    let reply_index = filter.unit.host().results.len();
    hangs.set(true);
    filter
        .unit
        .host()
        .queue
        .push_back(write_property(siid, piid, "12"));

    // Sample the 10 ms reset pulse while receiving the host command. The
    // first attempt must fail before reading or writing any tag data.
    for _ in 0..400 {
        filter.unit.run(5);
        if refused.get() > 0 && both!(filter.unit, b => b.mcu.sys.p.f4.level(reset.0, reset.1)) {
            assert_eq!(filter.reads(), reads_before);
            assert!(filter
                .reader
                .borrow()
                .tag
                .as_ref()
                .unwrap()
                .writes
                .is_empty());
            hangs.set(false);
            break;
        }
    }
    assert!(
        !hangs.get(),
        "the failed reader start did not trigger a reset"
    );
    filter.wait_for_use_scan(reads_before, 2500);
    assert_eq!(
        filter.unit.host().results[reply_index].1.trim(),
        format!("result {siid} {piid} 0")
    );
    filter.expect_explicit_use(12, reads_before, 0);

    filter.unit.door(true);
    filter.unit.run(300);
    assert_eq!(filter.unit.set(siid, piid, "5"), filter.write_refusal());
    let reads_before_close = filter.reads();
    filter.unit.door(false);
    filter.wait_for_use_scan(reads_before_close, 2500);
    filter.unit.run(2000);
    filter.expect_hours(12);
    let reader = filter.reader.borrow();
    let tag = reader.tag.as_ref().unwrap();
    let seconds = 12 * SECONDS_PER_HOUR;
    assert_eq!(tag.uid(), uid);
    assert_eq!(tag.word(usize::from(USE_PAGE)), seconds);
    assert_eq!(tag.writes, [(USE_PAGE, seconds.to_le_bytes())]);
}

/// A lost reader revokes write access even if the same UID and hours are
/// still visible. Restoring the bus alone does not refresh the observation.
pub fn reader_loss_requires_a_new_read_for_write_access() {
    let mut filter = Filter::start(0);
    filter.stop_fan();
    filter.unit.establish();
    let (silent, refused) =
        both!(filter.unit, b => interrupt_reader(&b.mcu.sys, filter.reader.clone()));
    let (siid, piid) = filter.unit.expected().set_filter_hours;
    // The V17 fixture uses its default lifetime. Mapped SET accepts up to 10,000 h.
    let maximum = if filter.unit.id == "mb3" {
        3500
    } else {
        10_000
    };
    let available = format!(r#"result 91 62 0 "1,{siid},{piid},1,0,{maximum},1,0""#);
    assert_eq!(filter.query_write_range().trim(), available);
    let reads = filter.reads();

    silent.set(true);
    assert_eq!(
        filter.unit.set(siid, piid, "10"),
        0,
        "the current tag was readable"
    );
    filter.unit.run(2000);
    assert!(refused.get() > 0);
    filter.expect_write_refused("20");
    filter.expect_hours(10);

    silent.set(false);
    filter.unit.run(2000);
    filter.expect_write_refused("30");
    filter.expect_hours(10);
    assert_eq!(filter.reads(), reads, "unexpected read before closure");

    filter.unit.door(true);
    filter.unit.run(200);
    filter.unit.door(false);
    filter.wait_for_use_scan(reads, 2000);
    assert_eq!(filter.query_write_range().trim(), available);
    assert!(
        filter
            .reader
            .borrow()
            .tag
            .as_ref()
            .unwrap()
            .writes
            .is_empty(),
        "closure replayed a write before the next request"
    );
    let reads = filter.reads();
    assert_eq!(
        filter.unit.set(siid, piid, "30"),
        0,
        "fresh read restores write access"
    );
    filter.expect_explicit_use(30, reads, 0);
    // Elite exposes the counter on 4:3 but its 10:1 address is write-only.
    let expected = if filter.unit.id == "meb1" {
        "-4004"
    } else {
        "30"
    };
    assert_eq!(filter.unit.get(siid, piid), expected);
    assert!(!filter.reader.borrow().field_on());
}

pub fn opening_after_the_filter_info_read_cancels_the_write() {
    opening_during_filter_read_cancels_write(1);
}

pub fn opening_during_the_filter_use_read_cancels_the_write() {
    opening_during_filter_read_cancels_write(2);
}

/// Exercise both protected read milestones. An adjustment already
/// submitted to the tag cannot be recalled by changing the contact.
fn opening_during_filter_read_cancels_write(protected_reads: u64) {
    let mut filter = Filter::start(USED_SECONDS);
    for (siid, piid, value) in filter.unit.favorite_run() {
        filter.unit.change(siid, piid, value);
    }
    filter.unit.run(2000);
    assert!(filter.unit.clock() > 0);

    let reads_before = filter.reads();
    let (siid, piid) = filter.unit.expected().set_filter_hours;
    let reply_index = filter.unit.host().results.len();
    filter
        .unit
        .host()
        .queue
        .push_back(write_property(siid, piid, "12"));

    let started = filter.unit.now_ms();
    while filter.reads() < reads_before + protected_reads {
        assert!(
            filter.unit.now_ms() - started < 2500,
            "protected read did not start"
        );
        filter.unit.run(1);
    }
    assert_eq!(
        filter.reads(),
        reads_before + protected_reads,
        "the fixture missed the selected protected read"
    );
    assert!(filter.reader.borrow().field_on());
    assert!(filter
        .reader
        .borrow()
        .tag
        .as_ref()
        .unwrap()
        .writes
        .is_empty());
    assert!(filter.unit.clock() > 0);

    filter.unit.door(true);
    filter.wait_for_use_scan(reads_before, 2500);
    assert!(
        filter
            .reader
            .borrow()
            .tag
            .as_ref()
            .unwrap()
            .writes
            .is_empty(),
        "the reader wrote to the tag before the contact closed"
    );
    assert_eq!(filter.unit.clock(), 0, "opening did not stop the motor");
    let reads_before_close = filter.reads();
    filter.unit.door(false);
    // A canceled scan goes idle. Observing a new read of both pages after
    // closure verifies that control received the opening and requested a
    // fresh observation. It must not replay the accepted adjustment.
    filter.wait_for_use_scan(reads_before_close, 2500);
    filter.unit.run(2000);
    assert_eq!(
        filter.unit.host().results[reply_index].1.trim(),
        format!("result {siid} {piid} 0")
    );
    let reader = filter.reader.borrow();
    let tag = reader.tag.as_ref().unwrap();
    assert!(
        tag.writes.is_empty(),
        "the canceled adjustment reached the tag"
    );
    assert_eq!(tag.word(usize::from(USE_PAGE)), USED_SECONDS);
    drop(reader);
    filter.expect_hours(USED_HOURS);
}
