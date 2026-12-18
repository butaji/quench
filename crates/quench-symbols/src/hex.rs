//! The hexadecimal addresses `nm`, `objdump`, lld and Lackey print. Shared with the layout
//! projector, a build script that cannot depend on this crate.

/// The radix of those addresses, without a prefix.
pub const HEX_RADIX: u32 = 16;

/// Parses a hexadecimal address word.
pub fn hex(word: &str) -> Option<u64> {
    u64::from_str_radix(word, HEX_RADIX).ok()
}
