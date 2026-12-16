//! The values a register frame trades in: an instruction's constant, a Wasm scalar's
//! representation, a staged instruction's outcome and a vector's width.

#[cfg(not(stencil_build))]
use {crate::typed_ir::Type, quench_facts::ids::TextId};

/// Stencils only receive materialized words. The other stages can defer a
/// literal until linking or a host binding until entry, never both.
#[derive(Clone, Copy)]
enum Binding {
    Word,
    #[cfg(not(stencil_build))]
    Text(TextId),
    #[cfg(not(stencil_build))]
    Argument(u32),
}

/// A constant an instruction materializes: its value and the semantic type a stage that
/// keeps type facts records for it.
#[derive(Clone, Copy)]
pub struct Constant {
    pub value: crate::Value,
    #[cfg(not(stencil_build))]
    pub ty: Type,
    binding: Binding,
}

impl Constant {
    pub(in crate::staged) const UNDEFINED: Self = Self {
        value: crate::Value::UNDEFINED,
        #[cfg(not(stencil_build))]
        ty: Type::UNDEFINED,
        binding: Binding::Word,
    };

    /// A constant whose type the stage does not keep.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn untyped(value: crate::Value) -> Self {
        Self {
            value,
            #[cfg(not(stencil_build))]
            ty: Type::ANY,
            binding: Binding::Word,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::staged) fn argument_index(self) -> Option<u32> {
        match self.binding {
            #[cfg(not(stencil_build))]
            Binding::Argument(index) => Some(index),
            _ => None,
        }
    }
}

#[cfg(not(stencil_build))]
#[path = "bindings.rs"]
mod bindings;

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
