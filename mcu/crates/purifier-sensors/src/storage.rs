//! Verified EEPROM synchronisation. One owner runs load and flush on its bus.
//! Clients only change desired scalar values. The immutable boot image is separate.
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use drv_ee24::{Ee24, LoadError, PAGE};
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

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
    /// Decode a scalar from exactly its mapped bytes. Longer records are explicit byte writes.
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

/// One storage instance. N counts mapped scalar and byte fields, not bytes of the image.
pub struct Storage<C, const N: usize> {
    device: Ee24,
    codec: C,
    recognised: AtomicBool,
    target: [AtomicU32; N],
    confirmed: [AtomicU32; N],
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

    /// Record a new target. Return whether the writer should wake.
    pub fn want(&self, index: usize, value: u32) -> bool {
        let Some((target, width)) = self.writable_scalar(index) else {
            return false;
        };
        self.codec.encode(index, value, &mut [0u8; 4][..width])
            && target.swap(value, Ordering::Relaxed) != value
    }

    /// Saturating increment of an unsigned counter, within the mapped width. A word
    /// that was never written holds only ones, which is -1: it counts on from there,
    /// where saturating would keep it there for good.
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

    /// Verify the caller's full buffer. Ok(false) preserves the backup while keeping writes off.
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
                stored.store(v, Ordering::Relaxed);
                target.store(v, Ordering::Relaxed);
            }
        }
        self.recognised.store(true, Ordering::Release);
        Ok(true)
    }

    /// Save a non-scalar record using exactly the requested field width, in one page.
    /// The caller owns the long record. No extra copy is reserved per field.
    pub async fn save_record<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        index: usize,
        data: &[u8],
    ) -> bool {
        if index >= N || !self.recognised.load(Ordering::Acquire) {
            return false;
        }
        let Some(field) = self.codec.field(index) else {
            return false;
        };
        field.width > 4
            && field.writable
            && data.len() == usize::from(field.width)
            && self
                .write_verified(bus, delay, usize::from(field.address), data)
                .await
    }

    /// One pass over dirty scalars. A request received during read-back stays pending.
    pub async fn flush<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        mut report: impl FnMut(&'static str, Sync),
    ) {
        for (index, (stored, target)) in self.confirmed.iter().zip(&self.target).enumerate() {
            let v = target.load(Ordering::Relaxed);
            if v == stored.load(Ordering::Relaxed) {
                continue;
            }
            let Some(field) = self.codec.field(index) else {
                continue;
            };
            if !self.recognised.load(Ordering::Acquire) {
                report(field.name, Sync::Held);
                break;
            }
            let mut word = [0u8; 4];
            let Some(bytes) = word.get_mut(..usize::from(field.width)) else {
                continue;
            };
            if field.writable
                && self.codec.encode(index, v, bytes)
                && self
                    .write_verified(bus, delay, usize::from(field.address), bytes)
                    .await
            {
                stored.store(v, Ordering::Relaxed);
                report(field.name, Sync::Saved(v));
            } else {
                report(field.name, Sync::Failed);
            }
        }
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
