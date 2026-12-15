//! The value-type vocabulary: the semantic `Type` lattice, its integer ranges and the machine `Representation`s, as pure
//! data and order with no heap or VM behind them. The runtime's `typed_ir` re-exports them, and the b-jit stencils mount
//! this file by `#[path]`, so both tiers fold the same facts. Each child is mounted by an explicit `#[path]`, so the mount
//! resolves the same files in every crate that includes this one.

#[path = "types/int_range.rs"]
mod int_range;
#[path = "types/int_type.rs"]
mod int_type;
#[path = "types/representation.rs"]
mod representation;
#[path = "types/semantic.rs"]
mod semantic;

pub use int_range::IntRange;
pub use representation::Representation;
pub use semantic::{ANY_LANGUAGES, Languages, Type, TypeKind, language_bit};

/// An ECMAScript language type; `Function` marks callable objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    Undefined,
    Null,
    Boolean,
    Number,
    String,
    Symbol,
    BigInt,
    Object,
    Function,
}

impl ValueType {
    /// Whether the type is `undefined` or `null`.
    #[inline]
    pub fn is_nullish(self) -> bool {
        matches!(self, ValueType::Undefined | ValueType::Null)
    }
}

/// The shift that keeps a 32-bit shift count within its width: a count reads its low five bits.
pub const WORD32_SHIFT_MASK: u32 = u32::BITS - 1;
