//! The Cranelift types of compiled Wasm values: a value's machine type, and the class of
//! registers that hold it.

use cranelift_codegen::ir::{self, types};

/// The machine type compiled code holds a Wasm vector in (`Slot::Vector`).
pub const VECTOR_IR: ir::Type = types::I8X16;

/// A value's width inside compiled code. Each register has an integer and a
/// float view per width (`View`); a write defines both, so the analysis
/// tracks only the width and a reinterpretation is free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[quench_macros::test_visible]
pub enum Kind {
    I32,
    I64,
    /// A reference (funcref, externref, anyref, GC references). Its Wasm bits are its Value bits,
    /// held in a 64-bit word like an `I64`; the analysis keeps it apart so only reference
    /// operations read it, and the frame roots its registers across calls (`wasm_roots`).
    Reference,
}

impl Kind {
    #[inline]
    pub fn of(ty: quench_runtime::WasmType) -> Option<Self> {
        match ty {
            quench_runtime::WasmType::I32 | quench_runtime::WasmType::F32 => Some(Self::I32),
            quench_runtime::WasmType::I64 | quench_runtime::WasmType::F64 => Some(Self::I64),
            quench_runtime::WasmType::Reference { .. } => Some(Self::Reference),
            _ => None,
        }
    }

    #[quench_macros::test_visible]
    pub fn ir(self) -> ir::Type {
        match self {
            Self::I32 => types::I32,
            Self::I64 | Self::Reference => types::I64,
        }
    }

    /// The Wasm type of the register's integer view: a reference's bits live in the `I64` view.
    pub fn integer(self) -> quench_runtime::WasmType {
        match self {
            Self::I32 => quench_runtime::WasmType::I32,
            Self::I64 | Self::Reference => quench_runtime::WasmType::I64,
        }
    }

    pub fn lane(self) -> quench_runtime::staged::machine::Lane {
        use quench_runtime::staged::machine::Lane;
        match self {
            Self::I32 => Lane::I32,
            Self::I64 | Self::Reference => Lane::I64,
        }
    }
}

/// The machine type of a scalar Wasm type.
pub fn scalar_ir(ty: quench_runtime::WasmType) -> ir::Type {
    match ty {
        quench_runtime::WasmType::I32 => types::I32,
        quench_runtime::WasmType::I64 => types::I64,
        quench_runtime::WasmType::F32 => types::F32,
        quench_runtime::WasmType::F64 => types::F64,
        _ => unreachable!("compiled values are numeric scalars"),
    }
}
