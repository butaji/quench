//! The runtime's `crate::` paths as the shared staged rows name them, so the rows in
//! `quench-runtime/src/staged/*.rs` compile unchanged under the stencil build: the layout
//! numbers (`layout.rs`), a bare `Value`, and the stage the rows run on (`StencilStage`).

use crate::layout::value_encoding::{is_double_bits, is_int_bits};
pub(crate) use crate::layout::words;

/// A tagged word. Only its constants and bit conversions exist here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Value(u64);

impl Value {
    pub(crate) const NULL: Self = Self(words::NULL);
    pub(crate) const UNDEFINED: Self = Self(words::UNDEFINED);
    pub(crate) const DELETED: Self = Self(words::DELETED);
    pub(crate) const FALSE: Self = Self(words::FALSE);
    pub(crate) const TRUE: Self = Self(words::TRUE);
    pub(crate) const fn to_bits(self) -> u64 {
        self.0
    }
    pub(crate) const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }
    /// What the shared rows' interpreter-side readers ask of a word; no stencil row calls them.
    pub(crate) const fn is_deleted(self) -> bool {
        self.0 == words::DELETED
    }
    pub(crate) const fn heap_index(self) -> Option<u32> {
        if self.0 & words::TAG_MASK == words::HEAP_TAG {
            Some(self.0 as u32)
        } else {
            None
        }
    }
    /// The canonical NaN, as the runtime's `Value::NAN`.
    pub(crate) const NAN: Self = Self(words::CANONICAL_NAN);
    /// The runtime's `Value::boolean`.
    pub(crate) const fn boolean(value: bool) -> Self {
        if value { Self::TRUE } else { Self::FALSE }
    }
    /// The runtime's `Value::integer`: the int32 tag and the payload's low 32 bits.
    pub(crate) const fn integer(value: i32) -> Self {
        Self(crate::layout::value_encoding::int_bits(value))
    }
    /// The runtime's `Value::number`: an integral value within int32 (but not -0) as an
    /// int32, NaN as the canonical NaN, any other double as its bits: `value_encoding::number_bits`,
    /// through `words::canonical`, which the stencil rows also call.
    #[inline(always)]
    pub(crate) fn number(value: f64) -> Self {
        Self(crate::words::canonical(value))
    }
}


// The edge's value-type vocabulary (`quench-edge/src/types.rs`: the `Type` lattice, `IntRange`, `Representation` and
// `ValueType`), included unchanged. Its `crate::` paths resolve to the items here: the lattice trait, the ids and the
// value encoding. `binding.rs` stays the runtime's, mounted beside it.
#[path = "../../quench-runtime/src/typed_ir/binding.rs"]
mod binding;
#[path = "../../quench-edge/src/lattice.rs"]
pub(crate) mod lattice;
// The edge's dense ids (`ShapeId`), included unchanged for the lattice's direct-object shape.
#[path = "../../quench-edge/src/id.rs"]
#[allow(dead_code)]
pub(crate) mod id;
#[path = "../../quench-edge/src/types.rs"]
pub(crate) mod types;
// The edge's held words and the proofs they name (`quench-edge/src/{held,fact,kind,predicate,proof,site}.rs`), the
// files the runtime's staged rows reach through `quench_edge`. Their `crate::` paths resolve at the stencil root
// (`rows.rs`), which re-exports these modules by name.
#[path = "../../quench-edge/src/fact.rs"]
#[allow(dead_code)]
pub(crate) mod fact;
#[path = "../../quench-edge/src/held.rs"]
#[allow(dead_code)]
pub(crate) mod held;
#[path = "../../quench-edge/src/kind.rs"]
#[allow(dead_code)]
pub(crate) mod kind;
#[path = "../../quench-edge/src/predicate.rs"]
#[allow(dead_code)]
pub(crate) mod predicate;
#[path = "../../quench-edge/src/proof.rs"]
#[allow(dead_code)]
pub(crate) mod proof;
#[path = "../../quench-edge/src/site.rs"]
#[allow(dead_code)]
pub(crate) mod site;
/// The `quench_edge` names the runtime's staged proof rows name (`staged/proof.rs`).
pub(crate) mod edge {
    pub(crate) use super::fact::{DirectObject, Int32, Number, TypedView};
    pub(crate) use super::held::{Held, Pinned, Tested};
    pub(crate) use super::proof::Proven;
    pub(crate) use super::site::SiteFact;
}
pub(crate) use crate::layout::value_encoding as encoding;
pub(crate) use types::ValueType;
// The binary64 fields the runtime's Number conversions read (`float_layout.rs`), included unchanged.
#[path = "../../quench-runtime/src/float_layout.rs"]
pub(crate) mod float_layout;

/// The stencil's view of the runtime's `typed_ir`: the same `Type`, `TypeKind`, `IntRange` and
/// `Representation` the interpreter and the u-jit use, so a row folds the same facts.
pub(crate) mod typed_ir {
    pub(crate) use super::binding::{BindingTime, Division};
    pub(crate) use super::id::ShapeId;
    pub(crate) use super::lattice::Lattice;
    pub(crate) use super::types::{IntRange, Representation, Type, TypeKind, language_bit};
}

/// The runtime's Number conversions (ToInt32 and its kin), which a row folds into a constant operand.
#[path = "../../quench-runtime/src/value/number_conversion.rs"]
#[allow(dead_code)] // the rows take ToInt32 alone
mod number_conversion;

pub(crate) mod value {
    pub(crate) use super::number_conversion::{
        EXACT_I64_TRUNCATION_LIMIT, exact_uint32, number_to_u32,
    };
    pub(crate) use super::operations::WORD32_SHIFT_MASK;
    pub(crate) use crate::layout::value_encoding::{
        HEAP_FAMILY_BITS, HEAP_FAMILY_SHIFT, LOWER_WORD, NARROW_HEAP_FAMILIES, NarrowLayout,
        TAG_BOOL, TAG_DELETED, TAG_NULL, TAG_UNDEFINED, ValueLayout,
    };
    impl NarrowLayout {
        /// The process's upper-word table, which the one row that decodes a narrow value (the
        /// site field read, `heap_rows.rs`) is given as value hole 1.
        #[inline(always)]
        pub(crate) fn upper_words() -> *const u64 {
            crate::words::hole64::<{ crate::words::HOLE_A }>() as *const u64
        }
    }
}

/// ToInt32 and the clamp the staged rows convert by (`units.rs`).
#[path = "units.rs"]
pub(crate) mod units;

pub(crate) mod value_vec {
    pub(crate) use crate::layout::object_encoding::INLINE_PROPERTY_COUNT;
}

pub(crate) mod heap {
    pub(crate) use crate::layout::{
        DOUBLE_LEN, ELEMENT_RUN_CAPACITY_OFFSET, ELEMENT_RUN_HEADER_BYTES, ELEMENT_RUN_LEN_OFFSET,
        ELEMENT_RUN_OTHERS_OFFSET, ELEMENT_RUN_OWNERS_OFFSET, ELEMENT_RUN_STRIDE, ENCODED_LEN,
        ENVIRONMENT_RUN_FLAGS_OFFSET, ENVIRONMENT_RUN_HEADER_BYTES, ENVIRONMENT_RUN_LEN_OFFSET,
        ENVIRONMENT_RUN_SPARSE, ENVIRONMENT_RUN_STRIDE, ENVIRONMENT_RUN_TAG,
        LEN_FLAGS_MASK, NARROW_LEN, NATIVE_ARRAY_LAYOUT, NATIVE_ENVIRONMENT_LAYOUT,
        NATIVE_FUNCTION_LAYOUT, NATIVE_OBJECT_LAYOUT, NATIVE_RECORD_CURSOR_LAYOUT,
        NATIVE_TYPED_ARRAY_LAYOUT, Origin, OTHERS_UNKNOWN,
        SMALL_STRING_ID_BASE, SMALL_STRING_ID_MASK, TypedArrayKind,
    };
    #[derive(Clone, Copy)]
    pub(crate) enum PlainPropertyStorage {
        PackedInline,
        Arena,
    }
    pub(crate) struct Object;
    pub(crate) struct ArrayObject;
    /// The environment arena's runs, which the stencils address by base and id (`Table::EnvironmentRuns`).
    pub(crate) struct EnvironmentRuns;
    pub(crate) struct Heap;
    /// The property arena's bases the interpreter's property reads take (`heap::PropertyTables`).
    #[derive(Clone, Copy)]
    pub(crate) struct PropertyTables {
        pub(crate) values: *const crate::Value,
        pub(crate) extras: *const u8,
    }
    /// The object layout table (`heap::layouts`) at its fixed address (`LAYOUT_TABLE_BASE`).
    pub(crate) mod layouts {
        use crate::layout::LAYOUT_CAPACITY;
        /// `heap::layouts::word`: the header word of the interned layout `id`.
        #[inline(always)]
        pub(crate) fn word(id: u32) -> u64 {
            // SAFETY: an interned id's entry, written before the id existed.
            unsafe { *(crate::layout::LAYOUT_TABLE_BASE as *const u64).add(id as usize) }
        }
        /// `heap::layouts::auxiliary`: the low half of layout `id`'s header word, 0 past the table.
        #[inline(always)]
        pub(crate) fn auxiliary(id: u32) -> u32 {
            if id as usize >= LAYOUT_CAPACITY {
                return 0;
            }
            // SAFETY: the runtime maps the table before any stencil runs; an entry below the
            // capacity is readable (zero until interned).
            unsafe { *(crate::layout::LAYOUT_TABLE_BASE as *const u64).add(id as usize) as u32 }
        }
    }
}

/// The Number operation rows, the runtime's own file: `crate::vm::operations` to the shared
/// rows, which name nothing else of the runtime.
#[path = "../../quench-runtime/src/vm/operations/number_rows.rs"]
pub(crate) mod operations;

pub(crate) mod vm {
    pub(crate) use super::operations;
    pub(crate) use crate::layout::NATIVE_FIELD_CACHE_LAYOUT;
    pub(crate) mod wtf16 {
        pub(crate) struct JsString;
        /// A flat string's units, as the runtime's `Units`: only the concrete callers of the
        /// shared string rows build one; no stencil does.
        #[derive(Clone, Copy)]
        #[allow(dead_code)]
        pub(crate) enum Units<'a> {
            Ascii(&'a [u8]),
            Latin1(&'a [u8]),
            Wide(&'a [u16]),
        }
    }
}

/// The runtime's own operand encodings (`bytecode/operands.rs`), so a row decodes the same words the
/// runtime writes; `bytecode` names them as the runtime's `crate::bytecode` does.
#[path = "../../quench-runtime/src/bytecode/operands.rs"]
#[allow(dead_code)] // the rows read part of the encodings
mod operands;

/// A literal's element registers (`bytecode/register_list.rs`), which an allocation row carries.
#[path = "../../quench-runtime/src/bytecode/register_list.rs"]
#[allow(dead_code)]
mod register_list;

/// The interned id newtypes (`bytecode/ids.rs`): a register and an atom are distinct types here too.
#[path = "../../quench-runtime/src/bytecode/ids.rs"]
mod ids;

/// The register, atom and operand names the staged rows take.
pub(crate) mod bytecode {
    pub(crate) use super::ids::{Atom, Register};
    pub(crate) use super::operands::{
        ConstructArguments, FieldBase, FieldLookup, Operand, OperandKind, REGISTER_MASK,
        RegisterWindow, SET_THIS_REGISTER,
    };
    pub(crate) use super::register_list::{ARRAY_LITERAL_WINDOW, RegisterList};
}
