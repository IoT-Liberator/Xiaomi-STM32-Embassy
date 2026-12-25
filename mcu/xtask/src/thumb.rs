//! Thumb instructions in a section of an ELF, as far as `entry_code` reads them.
use anyhow::{Context, Result};

/// `cpsid i`.
pub const CPSID_I: u16 = 0xb672;

/// Decodes a 32-bit Thumb-2 `b.w` or `bl` at `address`: returns (is `bl`, target).
pub fn branch_target(first: u16, second: u16, address: u64) -> Option<(bool, u64)> {
    if first & 0xf800 != 0xf000 || second & 0x9000 != 0x9000 {
        return None;
    }
    let link = second & 0x4000 != 0;
    let s = u32::from(first >> 10) & 1;
    let j1 = u32::from(second >> 13) & 1;
    let j2 = u32::from(second >> 11) & 1;
    let i1 = !(j1 ^ s) & 1;
    let i2 = !(j2 ^ s) & 1;
    let imm = (s << 24)
        | (i1 << 23)
        | (i2 << 22)
        | ((u32::from(first) & 0x3ff) << 12)
        | ((u32::from(second) & 0x7ff) << 1);
    // Sign-extend the 25-bit offset.
    let offset = i64::from((imm << 7).cast_signed() >> 7);
    let target = address.checked_add(4)?.checked_add_signed(offset)?;
    Some((link, target))
}

pub struct Code<'a> {
    pub data: &'a [u8],
    pub address: u64,
}

impl Code<'_> {
    pub fn halfword(&self, address: u64) -> Result<u16> {
        let offset = usize::try_from(
            address
                .checked_sub(self.address)
                .context("instruction before its section")?,
        )?;
        let bytes = self
            .data
            .get(offset..offset.checked_add(2).context("instruction range")?)
            .context("instruction outside its section")?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_branches_of_a_real_build() {
        // `b.w 0x800c5c8` at 0x800c632 and `bl 0x800c620` at 0x800c5c8, taken from a build.
        assert_eq!(
            branch_target(0xf7ff, 0xbfc9, 0x0800_c632),
            Some((false, 0x0800_c5c8))
        );
        assert_eq!(
            branch_target(0xf000, 0xf82a, 0x0800_c5c8),
            Some((true, 0x0800_c620))
        );
        // Not a 32-bit branch: `cpsid i`, `ldr r0, [pc, #8]`.
        assert_eq!(branch_target(CPSID_I, 0xf7ff, 0), None);
        assert_eq!(branch_target(0x4802, 0xf380, 0), None);
    }
}
