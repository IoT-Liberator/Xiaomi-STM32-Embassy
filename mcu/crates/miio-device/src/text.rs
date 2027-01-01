//! Bounded ASCII writers. A short caller buffer fails the write; it never panics.

/// Shared formatter for the legacy and numeric `MIoT` links. Reserve the
/// terminator in the caller, including when a field does not fit.
pub enum Number {
    /// Signed decimal.
    Integer(i32),
    /// Fixed point with a single digit after the decimal separator.
    Tenths(i16),
    /// BLE protocol revision, at least four digits.
    Revision(u16),
}

impl Number {
    /// Return the number of bytes written, or None for a short buffer.
    pub fn encode(self, out: &mut [u8]) -> Option<usize> {
        let mut writer = Writer::new(out);
        self.write(&mut writer).ok()?;
        Some(writer.len())
    }

    pub(crate) fn write(self, writer: &mut Writer<'_>) -> Result<(), ()> {
        match self {
            Self::Integer(value) => writer.i32(value),
            Self::Tenths(value) => writer.deci(value),
            Self::Revision(value) => {
                for place in [1000, 100, 10] {
                    if value < place {
                        writer.byte(b'0')?;
                    }
                }
                writer.u16(value)
            }
        }
    }
}

/// Cursor into a caller-owned buffer.
pub(crate) struct Writer<'a> {
    out: &'a mut [u8],
    at: usize,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(out: &'a mut [u8]) -> Self {
        Self { out, at: 0 }
    }

    pub(crate) const fn len(&self) -> usize {
        self.at
    }

    pub(crate) fn str(&mut self, text: &str) -> Result<(), ()> {
        self.bytes(text.as_bytes())
    }

    pub(crate) fn byte(&mut self, value: u8) -> Result<(), ()> {
        self.bytes(&[value])
    }

    pub(crate) fn sp(&mut self) -> Result<(), ()> {
        self.byte(b' ')
    }

    pub(crate) fn cr(&mut self) -> Result<(), ()> {
        self.byte(b'\r')
    }

    /// Bytes still free.
    pub(crate) fn room(&self) -> usize {
        self.out.len().saturating_sub(self.at)
    }

    /// Drop everything written after `at`, a value [`Self::len`] returned.
    pub(crate) fn rewind(&mut self, at: usize) {
        self.at = self.at.min(at);
    }

    /// Signed decimal.
    pub(crate) fn i32(&mut self, value: i32) -> Result<(), ()> {
        if value < 0 {
            self.byte(b'-')?;
        }
        self.u32(value.unsigned_abs())
    }

    pub(crate) fn u16(&mut self, value: u16) -> Result<(), ()> {
        self.u32(u32::from(value))
    }

    pub(crate) fn digits(&mut self, value: [u8; 4]) -> Result<(), ()> {
        self.byte(value.first().copied().ok_or(())?)?;
        self.byte(value.get(1).copied().ok_or(())?)?;
        self.byte(value.get(2).copied().ok_or(())?)?;
        self.byte(value.get(3).copied().ok_or(())?)
    }

    pub(crate) fn u32(&mut self, mut value: u32) -> Result<(), ()> {
        let mut rev = [0u8; 10];
        let mut count = 0usize;
        loop {
            let digit = value.checked_rem(10).ok_or(())?;
            let byte = u8::try_from(digit).map_err(|_| ())?;
            *rev.get_mut(count).ok_or(())? = b'0'.saturating_add(byte);
            count = count.saturating_add(1);
            value = value.checked_div(10).ok_or(())?;
            if value == 0 {
                break;
            }
        }
        while count > 0 {
            count = count.saturating_sub(1);
            self.byte(rev.get(count).copied().ok_or(())?)?;
        }
        Ok(())
    }

    /// Lower-case hex without leading zeros, as C `%x`.
    pub(crate) fn hex(&mut self, value: u8) -> Result<(), ()> {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let high = usize::from(value >> 4);
        if high != 0 {
            self.byte(DIGITS.get(high).copied().ok_or(())?)?;
        }
        self.byte(DIGITS.get(usize::from(value & 0x0f)).copied().ok_or(())?)
    }

    /// One decimal place, matching MIIO number spelling for temperature.
    pub(crate) fn deci(&mut self, value: i16) -> Result<(), ()> {
        if value < 0 {
            self.byte(b'-')?;
        }
        let abs = value.unsigned_abs();
        let whole = abs.checked_div(10).ok_or(())?;
        let frac = abs.checked_rem(10).ok_or(())?;
        let frac = u8::try_from(frac).map_err(|_| ())?;
        self.u16(whole)?;
        self.byte(b'.')?;
        self.byte(b'0'.saturating_add(frac))
    }

    fn bytes(&mut self, data: &[u8]) -> Result<(), ()> {
        let end = self.at.checked_add(data.len()).ok_or(())?;
        self.out
            .get_mut(self.at..end)
            .ok_or(())?
            .copy_from_slice(data);
        self.at = end;
        Ok(())
    }
}

pub(crate) fn write_line(
    out: &mut [u8],
    body: impl FnOnce(&mut Writer<'_>) -> Result<(), ()>,
) -> Option<usize> {
    let mut writer = Writer::new(out);
    body(&mut writer).ok()?;
    writer.cr().ok()?;
    Some(writer.len())
}

#[test]
fn bounded_numbers_match_the_wire_even_at_the_limits() {
    for (value, expected) in [
        (Number::Integer(i32::MIN), "-2147483648"),
        (Number::Integer(i32::MAX), "2147483647"),
        (Number::Revision(0), "0000"),
        (Number::Revision(58), "0058"),
        (Number::Revision(u16::MAX), "65535"),
        (Number::Tenths(-1), "-0.1"),
        (Number::Tenths(0), "0.0"),
        (Number::Tenths(i16::MIN), "-3276.8"),
    ] {
        let mut out = [0; 12];
        assert_eq!(value.encode(&mut out), Some(expected.len()));
        assert!(out.starts_with(expected.as_bytes()));
    }
    assert_eq!(Number::Revision(58).encode(&mut [0; 3]), None);
}
