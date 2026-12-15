//! The typed IR's facts: semantic types, machine representations and binding times,
//! shared by every native lowering (lane bodies, OSR regions, the AOT residual).
//! One authority for each; `vm::specialize` holds the Futamura projections that use them.
//!
//! A representation is not a JavaScript type, and a profile observation is not
//! a proof. A region may specialize an observed representation only by keeping
//! the corresponding guard obligation in its verified entry/definition plan.

use crate::Value;

mod exact_ranges;
mod reals;
pub use reals::Reals;
pub use exact_ranges::{ExactRanges, IntRangeArithmetic};
pub use quench_edge::types::{
    ANY_LANGUAGES, IntRange, Languages, Representation, Type, TypeKind, ValueType, language_bit,
};
pub use quench_edge::{Lattice, ShapeId};
mod layout_set;
mod slot_type;
pub use layout_set::LayoutSet;
pub use slot_type::{Referent, SlotObservation, SlotType};

/// An element index is below its array's length, which every layout stores in 32 bits: it
/// lies within `IntRange::EXACT`, so an index word and the Number it came from agree on it.
const _: () = assert!((crate::bytecode::MAX_ARRAY_LENGTH as i64) <= IntRange::EXACT.max);

/// Whether residual execution can export ownership or enter another guest activation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reentry {
    Closed,
    Possible,
}

mod binding;
pub use binding::{BindingTime, Division};

/// The semantic type a runtime `Value` word has: the lattice (`Type`, the edge's) read off a word, which needs the
/// runtime's `Value` predicates, so its constructors are this extension trait rather than inherent methods.
pub trait TypeOfValue: Sized {
    /// A function identity protected by a published weak binding and a
    /// dominating value check. It cannot cross collection or realm retirement.
    fn function(identity: Value) -> Option<Self>;
    /// Facts available from a canonical value alone. Heap language types need
    /// a semantic descriptor; an opaque heap locator remains explicitly ANY.
    fn immediate(value: Value) -> Self;
}

impl TypeOfValue for Type {
    fn function(identity: Value) -> Option<Self> {
        (identity.direct_function_index().is_some() || identity.legacy_heap_index().is_some())
            .then(|| Self::function_identity(identity.to_bits()))
    }

    fn immediate(value: Value) -> Self {
        if value.as_int().is_some() {
            Self::INT32
        } else if value.as_number().is_some() {
            Self::NUMBER
        } else if value.as_bool().is_some() {
            Self::language(ValueType::Boolean)
        } else if value.is_null() {
            Self::language(ValueType::Null)
        } else if value.is_undefined() {
            Self::language(ValueType::Undefined)
        } else if value.direct_object_index().is_some() {
            Self::DIRECT_OBJECT_FAMILY
        } else if value.direct_string_index().is_some() {
            Self::language(ValueType::String)
        } else if value.is_record() {
            Self::language(ValueType::Object)
        } else {
            Self::ANY
        }
    }
}

#[cfg(test)]
mod tests;
