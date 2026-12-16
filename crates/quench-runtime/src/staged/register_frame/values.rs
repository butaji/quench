//! The values a register frame trades in: an instruction's constant, a Wasm scalar's
//! representation, a staged instruction's outcome and a vector's width.

use quench_facts::ids::TextId;
use crate::typed_ir::Type;

/// A constant an instruction materializes: its value and the semantic type a stage that
/// keeps type facts records for it.
#[derive(Clone, Copy)]
pub struct Constant {
    pub value: crate::Value,
    pub ty: Type,
    /// A literal whose address is assigned only when materializing the program: the set's text id of its text.
    /// The stencil build has no string constants.
    pub string_index: Option<TextId>,
    /// A run-invariant host binding. Its value is supplied at entry, never baked into code.
    pub(in crate::staged) argument: Option<u32>,
}

impl Constant {
    /// The non-string pool constants available before materialization. A string's text is the
    /// set's to give (`ProgramSet::text`), so a string pool index types as `None` here.
    #[cfg(not(stencil_build))]
    pub fn from_pool(program: &crate::ResidualProgram, index: usize) -> Option<Self> {
        use crate::Value;
        use crate::bytecode::Constant as Pool;
        let value = match program.constants.get(index)? {
            Pool::Number(number) => Value::number(*number),
            Pool::ExactInt64(integer) => Value::integer(i32::try_from(*integer).ok()?),
            Pool::Float64(float) => Value::from_float_bits64(float.to_bits()),
            Pool::Boolean(boolean) => Value::boolean(*boolean),
            Pool::Null => Value::NULL,
            Pool::Undefined => Value::UNDEFINED,
            _ => return None,
        };
        Some(Self::untyped(value))
    }

    /// The string constant of text id `text`, a literal with no machine address yet.
    #[cfg(not(stencil_build))]
    pub(in crate::staged) fn text(text: TextId) -> Self {
        Self {
            value: crate::Value::UNDEFINED,
            ty: Type::language(crate::ValueType::String),
            string_index: Some(text),
            argument: None,
        }
    }

    /// A string's placeholder cannot participate in a word comparison.
    #[inline]
    pub fn immediate(self) -> Option<crate::Value> {
        let text = Type::language(crate::ValueType::String);
        (self.argument.is_none() && !self.ty.is_subtype(text)).then_some(self.value)
    }

    /// A constant whose type the stage does not keep.
    #[inline(always)]
    pub const fn untyped(value: crate::Value) -> Self {
        Self {
            value,
            ty: Type::ANY,
            string_index: None,
            argument: None,
        }
    }
}

/// The representation a Wasm scalar takes in a register frame (`WasmFrame::wasm_read`, `WasmFrame::wasm_write`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WasmRep {
    /// An i32 or f32: its 32 bits, zero-extended; a register holds them as an encoded integer.
    Int32,
    /// An i64 or a boxed f64: its 64 bits in place, where the value is untagged.
    Bits64,
    /// A raw f64: its 64 bits as the register's machine word, never boxed or canonicalized.
    RawBits64,
    /// The register's tagged word as it is (a select's copy).
    Tagged,
}

/// A staged instruction's outcome: the word it produced, or where control goes.
pub enum Step<W, C> {
    /// The operation produced `W`; control falls through.
    Value(W),
    /// The operation transferred control to `C`.
    Control(C),
    /// The operation left at its miss edge (a failed guard), or a value's heap cell decides
    /// its truthiness: the interpreter must take its fallback path.
    Unresolved,
}

/// The bytes of a Wasm `v128` (`wasm::V128_BYTES`; the stencil build has no `wasm` module).
pub(crate) const VECTOR_BYTES: usize = 16;
