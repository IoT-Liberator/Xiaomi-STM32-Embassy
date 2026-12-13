//! One filter-tag observation. The board controls reset and scheduling. A product
//! callback interprets the selected tag and may omit fields that it cannot read.
use drv_clrc663::{Error, Reader, ntag, select};
use embedded_hal_async::i2c::I2c;
/// One read of the tag in the filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagRead {
    /// Seven-byte UID.
    pub uid: [u8; 7],
    /// Filter use stored on the tag, weighted seconds; `None` when the tag refused the password
    /// or the read.
    pub use_s: Option<u32>,
    /// Pages 4–7 as stored; `None` when they could not be read.
    pub pages: Option<[u8; 16]>,
}

/// A pending update for one known tag only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Update {
    /// Identity of the tag whose reading seeded the filter account.
    pub uid: [u8; 7],
    /// Use in weighted seconds.
    pub value: u32,
    /// Product-specific page for the use counter.
    pub page: u8,
}
/// Outcome of an optional use write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteStatus {
    /// No matching update or no change.
    Unchanged,
    /// The new value was read back successfully.
    Confirmed {
        /// Previous value.
        stored: u32,
        /// New value.
        value: u32,
    },
    /// Keep the last value that was actually read.
    Failed,
}

/// Select a tag, interpret its data using the product's reader and reconcile
/// the pending use, if any. Disable the field on all result paths.
pub async fn scan<B: I2c, R: Reader<B>>(
    reader: &mut R,
    bus: &mut B,
    contents: impl AsyncFnOnce(&mut R, &mut B, &[u8; 7]) -> (Option<[u8; 16]>, Option<u32>),
    target: Option<Update>,
) -> Result<(TagRead, WriteStatus), Error<B::Error>> {
    let result = async {
        reader.begin(bus).await?;
        let tag = select(reader, bus).await?;
        let uid: [u8; 7] = tag.uid().try_into().map_err(|_| Error::Frame)?;
        if tag.sak != 0 {
            return Err(Error::Frame);
        }
        let (pages, mut use_s) = contents(reader, bus, &uid).await;
        let mut status = WriteStatus::Unchanged;
        if let (Some(stored), Some(update)) = (use_s, target)
            && update.uid == uid
            && update.value != stored
        {
            let bytes = update.value.to_le_bytes();
            if ntag::write(reader, bus, update.page, bytes).await.is_ok()
                && let Ok(back) = ntag::read(reader, bus, update.page).await
                && back.starts_with(&bytes)
            {
                status = WriteStatus::Confirmed {
                    stored,
                    value: update.value,
                };
                use_s = Some(update.value);
            } else {
                status = WriteStatus::Failed;
            }
        }
        Ok((TagRead { uid, pages, use_s }, status))
    }
    .await;
    let _ = reader.idle(bus).await;
    result
}
