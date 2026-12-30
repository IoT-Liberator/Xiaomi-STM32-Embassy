//! Reader handoff for a single closed-door interval. The task in
//! storage/tag_task.rs owns the peripheral and performs the page write.
//! TagAccount in account.rs retains the counter across invalidation.
use crate::Appliance;
use purifier_sensors::rfid::WriteIntent;

impl Appliance {
    /// Reconcile the authenticated tag's counter. A true result requests
    /// writing [`Self::filter_use`] back to the same tag.
    pub fn tag_read(&mut self, uid: [u8; 7], use_s: u32) -> bool {
        if self.io.contacts != 0 {
            return false;
        }
        let write_due = self.io.filter.read(uid, use_s);
        if self
            .io
            .link
            .model_state
            .tag
            .is_some_and(|tag| Some(tag.uid) != self.io.filter.current_uid())
        {
            self.clear_tag_request();
        }
        write_due
    }

    /// Pages 4 to 7 of the tag that was read last.
    pub fn tag_pages(&mut self, pages: [u8; 16]) {
        self.io.filter.describe(pages);
    }

    /// No tag, or none that can be read.
    pub fn tag_missing(&mut self) {
        self.io.filter.lost();
        self.clear_tag_request();
    }

    /// An open cover ends the current tag's authorization and queued writes.
    /// The cached use can still be reconciled after a new closed-cover read.
    pub fn invalidate_filter_tag(&mut self) {
        self.io.filter.forget();
        self.io.rescan = false;
        self.clear_tag_request();
    }

    fn clear_tag_request(&mut self) {
        self.io.link.model_state.tag = None;
        self.io.link.observe_filter_tag(false, false);
        self.io.link.model_state.filter_set = None;
    }

    /// Weighted use of the filter in seconds.
    #[must_use]
    pub fn filter_use(&self) -> u32 {
        self.io.filter.use_s()
    }

    /// Transfer the pending adjustment to the reader. A write is confirmed
    /// by a subsequent reader observation, not by submission.
    pub fn tag_written(&mut self) {
        self.io.filter.written();
    }

    /// One explicitly requested change may lower usage. Subsequent
    /// checkpoints only advance the same filter's counter.
    #[must_use]
    pub fn tag_write_intent(&self) -> WriteIntent {
        if self.io.filter.explicit_write() {
            WriteIntent::Explicit
        } else {
            WriteIntent::Checkpoint
        }
    }

    /// Pair an outstanding use update with the tag that earned it.
    #[must_use]
    pub fn pending_tag_write(&self) -> Option<([u8; 7], u32)> {
        if self.io.filter.write_due() {
            Some((self.io.filter.tag()?.uid, self.io.filter.use_s()))
        } else {
            None
        }
    }

    /// Request a scan after closure or when the tag needs a checkpoint.
    pub fn take_scan(&mut self) -> bool {
        core::mem::take(&mut self.io.rescan) || self.io.filter.write_due()
    }

    /// Whether a tag was read since a door was last open.
    #[must_use]
    pub fn tag_known(&self) -> bool {
        self.io.filter.known()
    }
}
