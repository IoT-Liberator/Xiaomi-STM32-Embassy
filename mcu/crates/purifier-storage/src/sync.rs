//! Verified EEPROM synchronisation. One owner runs load and flush on its bus.
//! Clients only change desired scalar values. The immutable boot image is separate.
//! The 3H stores its filter identity and usage together in `sync/filter_binding.rs`.
use crate::layout::{Layout, mb3::Cell};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use drv_ee24::{Ee24, LoadError, PAGE};
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

mod filter_binding;

/// One mapped field. Access, width, address and data interpretation belong to the codec.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    /// Diagnostic label.
    pub name: &'static str,
    /// Byte offset from the beginning of the device.
    pub address: u16,
    /// Number of bytes changed by one update.
    pub width: u8,
    /// False for fields only read at startup.
    pub writable: bool,
}

/// Product-specific schema. A slot in the service is a logical identifier, never
/// a physical EEPROM address supplied by a caller.
pub trait Codec {
    /// Recognise a verified image, including marker and expected length.
    fn recognises(&self, image: &[u8]) -> bool;
    /// Define field boundaries and write permissions.
    fn field(&self, index: usize) -> Option<Field>;
    /// Slots programmed as one page record, in physical order. The first
    /// slot identifies the record. The bus owner stages its words together.
    fn record(&self, _index: usize) -> Option<&'static [usize]> {
        None
    }
    /// Decode a scalar from exactly its mapped bytes. Longer fields have no scalar.
    fn decode(&self, _index: usize, data: &[u8]) -> Option<u32> {
        let mut bytes = [0u8; 4];
        bytes.get_mut(..data.len())?.copy_from_slice(data);
        Some(u32::from_le_bytes(bytes))
    }
    /// Encode a scalar into exactly its mapped bytes. Reject overflow instead of truncating.
    fn encode(&self, _index: usize, value: u32, dst: &mut [u8]) -> bool {
        let bytes = value.to_le_bytes();
        let Some((head, tail)) = bytes.split_at_checked(dst.len()) else {
            return false;
        };
        if tail.iter().any(|b| *b != 0) {
            return false;
        }
        dst.copy_from_slice(head);
        true
    }
}

/// The EEPROM and the requested and confirmed values of its fields.
/// N counts mapped fields, regardless of how many bytes each one occupies.
pub struct Storage<C, const N: usize> {
    device: Ee24,
    codec: C,
    recognised: AtomicBool,
    target: [AtomicU32; N],
    confirmed: [AtomicU32; N],
    unverified: [AtomicBool; N],
}

/// Result for one dirty field in a sync pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    /// A verified image of this model is not available.
    Held,
    /// Successfully read back the bytes for this value.
    Saved(u32),
    /// Rejected by the codec or no matching read-back.
    Failed,
}

impl<C: Codec, const N: usize> Storage<C, N> {
    /// Configure an instance without allocating an image buffer.
    #[must_use]
    pub const fn new(device: Ee24, codec: C) -> Self {
        Self {
            device,
            codec,
            recognised: AtomicBool::new(false),
            target: [const { AtomicU32::new(0) }; N],
            confirmed: [const { AtomicU32::new(0) }; N],
            unverified: [const { AtomicBool::new(false) }; N],
        }
    }

    /// The latest desired value, valid only for a recognised scalar.
    pub fn value(&self, index: usize) -> Option<u32> {
        if index >= N
            || !self.recognised.load(Ordering::Acquire)
            || !matches!(self.codec.field(index)?.width, 1..=4)
        {
            return None;
        }
        Some(self.target.get(index)?.load(Ordering::Relaxed))
    }

    fn writable_scalar(&self, index: usize) -> Option<(&AtomicU32, usize)> {
        let target = self.target.get(index)?;
        let field = self.codec.field(index)?;
        (field.writable && matches!(field.width, 1..=4))
            .then_some((target, usize::from(field.width)))
    }

    /// Record a target for the current image. Return whether the writer should wake.
    /// Submit live requests after the owner's successful load. Loading an image
    /// initializes the target fields from that image.
    pub fn want(&self, index: usize, value: u32) -> bool {
        let Some((target, width)) = self.writable_scalar(index) else {
            return false;
        };
        self.codec.encode(index, value, &mut [0u8; 4][..width])
            && target.swap(value, Ordering::Relaxed) != value
    }

    /// Increment an unsigned counter, up to the most its width holds. A word that was
    /// never written holds only ones, which counts as -1 and goes on from there:
    /// saturating would keep it there for good.
    pub fn add(&self, index: usize, amount: u32) -> bool {
        let Some((target, width)) = self.writable_scalar(index) else {
            return false;
        };
        let max = u32::MAX >> (8 * (4 - width));
        target
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                let new = if v == u32::MAX {
                    v.wrapping_add(amount)
                } else {
                    v.saturating_add(amount).min(max)
                };
                self.codec
                    .encode(index, new, &mut [0u8; 4][..width])
                    .then_some(new)
            })
            .is_ok()
    }

    /// Verify the caller's full buffer and initialize the stored and target values.
    /// Ok(false) preserves the backup while keeping writes off.
    pub async fn load<B: I2c>(
        &self,
        bus: &mut B,
        image: &mut [u8],
    ) -> Result<bool, LoadError<B::Error>> {
        self.recognised.store(false, Ordering::Release);
        self.device.load_verified(bus, image).await?;
        if !self.codec.recognises(image) {
            return Ok(false);
        }
        for (index, (stored, target)) in self.confirmed.iter().zip(&self.target).enumerate() {
            let Some(field) = self.codec.field(index) else {
                continue;
            };
            let start = usize::from(field.address);
            let len = usize::from(field.width);
            let Some(bytes) = image.get(start..start + len) else {
                return Ok(false);
            };
            if !(1..=PAGE).contains(&len) {
                return Ok(false);
            }
            if len <= 4 {
                let Some(v) = self.codec.decode(index, bytes) else {
                    return Ok(false);
                };
                self.unverified[index].store(false, Ordering::Relaxed);
                stored.store(v, Ordering::Relaxed);
                target.store(v, Ordering::Relaxed);
            }
        }
        self.recognised.store(true, Ordering::Release);
        Ok(true)
    }

    /// Stage only writable scalars from the owner's edited image. This also
    /// keeps read-only fields and unmapped bytes out of page writes.
    pub fn stage(&self, image: &[u8]) {
        if !self.recognised.load(Ordering::Acquire) || !self.codec.recognises(image) {
            return;
        }
        for index in 0..N {
            let Some(field) = self.codec.field(index) else {
                continue;
            };
            if field.writable && field.width <= 4 {
                let start = usize::from(field.address);
                if let Some(bytes) = image.get(start..start + usize::from(field.width))
                    && let Some(value) = self.codec.decode(index, bytes)
                {
                    self.want(index, value);
                }
            }
        }
    }

    /// One pass over dirty fields. A request received during read-back stays pending.
    pub async fn flush<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        report: impl FnMut(&'static str, Sync),
    ) {
        self.flush_except(bus, delay, &[], report).await;
    }

    async fn flush_except<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        skip: &[usize],
        mut report: impl FnMut(&'static str, Sync),
    ) {
        for index in 0..N {
            if skip.contains(&index) {
                continue;
            }
            if let Some((name, result)) = self.sync_field(index, bus, delay).await {
                report(name, result);
                if result == Sync::Held {
                    break;
                }
            }
        }
    }

    /// Program at most one dirty field per turn on a shared sensor bus.
    /// Continue after the last attempt so a bad cell cannot starve the rest.
    pub async fn flush_next<B: I2c, D: DelayNs>(
        &self,
        cursor: &mut usize,
        bus: &mut B,
        delay: &mut D,
    ) {
        for _ in 0..N {
            let index = *cursor % N;
            *cursor = (index + 1) % N;
            if self.sync_field(index, bus, delay).await.is_some() {
                break;
            }
        }
    }

    async fn sync_field<B: I2c, D: DelayNs>(
        &self,
        index: usize,
        bus: &mut B,
        delay: &mut D,
    ) -> Option<(&'static str, Sync)> {
        let single = [index];
        let slots = self.codec.record(index).unwrap_or(&single);
        if slots.first() != Some(&index) {
            return None;
        }
        let unverified = self.unverified.get(index)?;
        if !unverified.load(Ordering::Relaxed)
            && slots.iter().all(|&slot| {
                self.target.get(slot).map(|v| v.load(Ordering::Relaxed))
                    == self.confirmed.get(slot).map(|v| v.load(Ordering::Relaxed))
            })
        {
            return None;
        }
        let first = self.codec.field(index)?;
        if !self.recognised.load(Ordering::Acquire) {
            return Some((first.name, Sync::Held));
        }
        let start = usize::from(first.address);
        let mut page = [0; PAGE];
        let mut len = 0;
        for &slot in slots {
            let field = self.codec.field(slot)?;
            let value = self.target.get(slot)?.load(Ordering::Relaxed);
            let end = len + usize::from(field.width);
            if !field.writable
                || usize::from(field.address) != start + len
                || !self.codec.encode(slot, value, page.get_mut(len..end)?)
            {
                return Some((first.name, Sync::Failed));
            }
            len = end;
        }
        // Even a failed transfer may have programmed the field. Force
        // read-back on the next pass if the target returns to its old value.
        unverified.store(true, Ordering::Relaxed);
        if !self.write_verified(bus, delay, start, &page[..len]).await {
            return Some((first.name, Sync::Failed));
        }
        // Decode the exact bytes that were verified: a concurrent request may
        // already have replaced the target.
        for &slot in slots {
            let field = self.codec.field(slot)?;
            let offset = usize::from(field.address) - start;
            let value = self
                .codec
                .decode(slot, page.get(offset..offset + usize::from(field.width))?)?;
            self.confirmed.get(slot)?.store(value, Ordering::Relaxed);
        }
        unverified.store(false, Ordering::Relaxed);
        Some((
            first.name,
            Sync::Saved(self.confirmed.get(index)?.load(Ordering::Relaxed)),
        ))
    }

    /// Keep the 3H programming interval, attempts and read-back policy.
    async fn write_verified<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        start: usize,
        data: &[u8],
    ) -> bool {
        let mut scratch = [0; PAGE];
        let Some(back) = scratch.get_mut(..data.len()) else {
            return false;
        };
        for _ in 0..3 {
            if self.device.write_page(bus, start, data).await.is_err() {
                delay.delay_ms(2).await;
                continue;
            }
            for _ in 0..10 {
                delay.delay_ms(2).await;
                if self.device.read(bus, start, back).await.is_ok() {
                    if back == data {
                        return true;
                    }
                    break;
                }
            }
        }
        false
    }
}

impl Storage<Layout, { Cell::COUNT }> {
    /// Flush unrelated settings independently of a failed filter write.
    pub async fn flush_mb3_settings<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        report: impl FnMut(&'static str, Sync),
    ) {
        self.flush_except(bus, delay, &filter_binding::FIELDS, report)
            .await;
    }
}
