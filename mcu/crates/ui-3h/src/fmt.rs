//! Short strings without allocation.

use core::fmt::{self, Write};

/// A string of at most `N` bytes; writes past the end are cut.
#[derive(Clone, Copy, Debug)]
pub struct Buf<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Default for Buf<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Buf<N> {
    /// Empty.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    /// The text written so far.
    #[must_use]
    pub fn as_str(&self) -> &str {
        let bytes = self.bytes.get(..self.len).unwrap_or(&[]);
        // Only whole `str`s are copied in, so this cannot fail; fall back to "" regardless.
        core::str::from_utf8(bytes).unwrap_or("")
    }

    /// Format `args` into a new buffer.
    #[must_use]
    pub fn format(args: fmt::Arguments<'_>) -> Self {
        let mut b = Self::new();
        let _ = b.write_fmt(args);
        b
    }
}

impl<const N: usize> Write for Buf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = N.saturating_sub(self.len);
        if s.len() > room {
            // Cut at a character boundary.
            let mut cut = room;
            while !s.is_char_boundary(cut) {
                cut -= 1;
            }
            self.push(s.get(..cut).unwrap_or(""));
            return Err(fmt::Error);
        }
        self.push(s);
        Ok(())
    }
}

impl<const N: usize> Buf<N> {
    fn push(&mut self, s: &str) {
        let end = self.len + s.len();
        if let Some(dst) = self.bytes.get_mut(self.len..end) {
            dst.copy_from_slice(s.as_bytes());
            self.len = end;
        }
    }
}

/// `m:ss` for a number of seconds.
#[must_use]
pub fn mm_ss(secs: u32) -> Buf<8> {
    Buf::format(format_args!("{}:{:02}", secs / 60, secs % 60))
}
