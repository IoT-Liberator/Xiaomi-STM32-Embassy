//! Turning one image into another with page-aligned writes.

use crate::{Image, PAGE_SIZE, SIZE};

/// One write for the device: at most [`PAGE_SIZE`] bytes that never cross a page boundary.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PageWrite<'a> {
    /// Address of the first byte.
    pub address: u16,
    /// Bytes to write.
    pub data: &'a [u8],
}

impl core::fmt::Debug for PageWrite<'_> {
    /// Prints address and length only: the data may be device-specific.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PageWrite")
            .field("address", &self.address)
            .field("len", &self.data.len())
            .finish()
    }
}

impl Image {
    /// The writes that turn `self` into `target`: one per page that differs, spanning the first to the
    /// last differing byte of that page. Identical images yield nothing.
    pub fn diff<'a>(&'a self, target: &'a Image) -> impl Iterator<Item = PageWrite<'a>> {
        (0..SIZE / PAGE_SIZE).filter_map(move |page| {
            let base = page * PAGE_SIZE;
            let old = &self.as_bytes()[base..base + PAGE_SIZE];
            let new = &target.as_bytes()[base..base + PAGE_SIZE];
            let first = old.iter().zip(new).position(|(a, b)| a != b)?;
            let last = old.iter().zip(new).rposition(|(a, b)| a != b)?;
            let address = u16::try_from(base + first).ok()?;
            Some(PageWrite {
                address,
                data: &new[first..=last],
            })
        })
    }
}
