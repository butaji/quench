//! Slot to Cranelift type: the one mapping every lowering reads.

use cranelift_codegen::ir::{self, types};
use quench_machine::Slot;

use crate::{Clif, Sink};

/// Cranelift type that holds a value of `slot`; `pointer` is the target's pointer type.
#[must_use]
pub(crate) fn ir_type(slot: Slot, pointer: ir::Type) -> ir::Type {
    match slot {
        Slot::Bit => types::I8,
        Slot::I32 => types::I32,
        Slot::I64 | Slot::Tagged => types::I64,
        Slot::F64 => types::F64,
        Slot::F32 => types::F32,
        Slot::Address => pointer,
    }
}

/// Whether `slot` holds an IEEE float.
#[must_use]
pub(crate) fn is_float(slot: Slot) -> bool {
    match slot {
        Slot::F64 | Slot::F32 => true,
        Slot::Bit | Slot::I32 | Slot::I64 | Slot::Address | Slot::Tagged => false,
    }
}

/// Whether `slot` holds an integer (or a word of integer bits, such as a tagged value or address).
#[must_use]
pub(crate) fn is_integer(slot: Slot) -> bool {
    match slot {
        Slot::Bit | Slot::I32 | Slot::I64 | Slot::Address | Slot::Tagged => true,
        Slot::F64 | Slot::F32 => false,
    }
}

impl<S: Sink> Clif<'_, S> {
    /// Cranelift type of `slot` on this target.
    #[must_use]
    pub(crate) fn ty(&self, slot: Slot) -> ir::Type {
        ir_type(slot, self.pointer)
    }
}
