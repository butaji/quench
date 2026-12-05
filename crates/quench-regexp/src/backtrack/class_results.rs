//! `native::native_class_ends`' result words, which the regexp stencils read too (they include
//! this file by path).

/// The result where no match of the class is at the position.
pub const CLASS_NONE: usize = usize::MAX;
/// The result where the stack has no room for the shorter matches.
pub const CLASS_OVERFLOW: usize = usize::MAX - 1;
/// A packed result's count of shorter matches is above this many bits.
pub const CLASS_COUNT_SHIFT: u32 = u32::BITS;
