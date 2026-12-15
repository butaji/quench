//! The memo layout of a for-in state's valid flag (`quench-runtime` `vm::for_in_valid`): a memo is
//! `generation << GENERATION_SHIFT | offset`, and `offset` is a slot's byte offset in the flag table.

/// The low bits of a memo that hold its slot's byte offset (`SLOTS` words of 8 bytes, below `1 << 16`).
pub const OFFSET_MASK: u64 = 0xFFFF;
/// The bit a memo's generation starts at, above its offset.
pub const GENERATION_SHIFT: u32 = 16;
/// A slot's offset is its index shifted left by this (8-byte words).
pub const OFFSET_SHIFT: u32 = 3;
