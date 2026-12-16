//! Fibonacci hashing (Knuth, TAOCP 6.4): a key times 2^64 over the golden ratio, whose high
//! bits every key bit reaches, picks a slot of a power-of-two table.

/// 2^64 over the golden ratio, made odd.
pub const MULTIPLIER: u64 = 0x9e37_79b9_7f4a_7c15;

/// The slot of `key` in a table of `1 << bits` slots: the top `bits` bits of its product.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub const fn slot(key: u64, bits: u32) -> usize {
    (key.wrapping_mul(MULTIPLIER) >> (u64::BITS - bits)) as usize
}

/// `slot` over a 32-bit key: the multiplier's high half, the product's top `bits` bits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub const fn slot32(key: u32, bits: u32) -> usize {
    (key.wrapping_mul((MULTIPLIER >> u32::BITS) as u32) >> (u32::BITS - bits)) as usize
}
