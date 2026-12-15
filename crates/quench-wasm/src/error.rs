//! The Wasm frontend's one error type. Each refusal is a variant with its payload; the
//! messages are derived from the variants.

use std::fmt;

use quench_runtime::Diagnostic;

/// Why the frontend refused a binary or a text module.
#[derive(Debug)]
pub enum WasmError {
    /// The binary does not decode.
    Parse(wasmparser::BinaryReaderError),
    /// The WAT text does not parse or encode.
    Text(wast::Error),
    /// The binary decodes but fails wasmparser's validation.
    Validate(wasmparser::BinaryReaderError),
    /// The binary breaks a rule that wasmparser does not check.
    Rule(ValidationRule),
    /// The module is valid but the shared VM does not run it.
    Unsupported(UnsupportedReason),
}

impl WasmError {
    /// A lowering failure from quench-runtime, which names its own source and reason.
    pub(crate) fn lowering(error: Diagnostic) -> Self {
        Self::Unsupported(UnsupportedReason::Lowering(LoweringFailure(error)))
    }
}

impl fmt::Display for WasmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => write!(f, "parse error: {error}"),
            Self::Text(error) => write!(f, "parse error: {error}"),
            Self::Validate(error) => write!(f, "validate error: {error}"),
            Self::Rule(rule) => write!(f, "validate error: {rule}"),
            Self::Unsupported(reason) => write!(f, "unsupported shared Wasm: {reason}"),
        }
    }
}

impl std::error::Error for WasmError {}

/// A rule of the Wasm spec that wasmparser does not check, which the frontend enforces itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationRule {
    /// A subtype with a descriptor whose supertype has none.
    DescriptorSubtype,
    /// A branch hint that does not point at an `if` or `br_if`.
    BranchHintTarget,
}

impl fmt::Display for ValidationRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DescriptorSubtype => {
                f.write_str("sub type with descriptor does not match super type without descriptor")
            }
            Self::BranchHintTarget => {
                f.write_str("@metadata.code.branch_hint annotation: invalid target")
            }
        }
    }
}

/// A valid module the shared VM does not run.
#[derive(Debug)]
pub enum UnsupportedReason {
    /// quench-runtime refused to lower a function, constant or start entry.
    Lowering(LoweringFailure),
    /// The selected entry needs the typed Wasm boundary (i32 parameters and results only).
    TypedBoundary,
    /// The requested export is not a function of the module.
    UnknownFunctionExport(String),
    /// A global whose value type the shared VM does not hold.
    GlobalType,
    /// A shared global.
    SharedGlobal,
    /// A value type the shared VM does not hold.
    ValueType,
    /// An import of a kind the shared VM does not link.
    ImportKind,
    /// More imports than an import index can name.
    TooManyImports,
    /// A function with more locals than the shared VM holds.
    TooManyLocals,
    /// A section that needs instantiation state, or one the shared VM does not read.
    StatefulSection,
    /// A data segment whose memory the module does not declare.
    UnknownDataMemory,
    /// A reference initializer whose type the shared VM does not hold.
    ReferenceInitializerType,
    /// An element segment whose table the module does not declare.
    UnknownElementTable,
}

impl fmt::Display for UnsupportedReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lowering(failure) => fmt::Display::fmt(failure, f),
            Self::TypedBoundary => f.write_str("function requires the typed Wasm boundary"),
            Self::UnknownFunctionExport(name) => write!(f, "unknown function export: {name}"),
            Self::GlobalType => f.write_str("unsupported Wasm global type"),
            Self::SharedGlobal => f.write_str("unsupported shared Wasm global"),
            _ => self.fmt_rest(f),
        }
    }
}

impl UnsupportedReason {
    /// The text of the refusals `fmt` does not write itself.
    fn fmt_rest(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ValueType => f.write_str("unsupported Wasm value type"),
            Self::ImportKind => f.write_str("unsupported shared Wasm import kind"),
            Self::TooManyImports => f.write_str("too many Wasm imports"),
            Self::TooManyLocals => f.write_str("too many locals"),
            Self::StatefulSection => {
                f.write_str("module requires state, imports, or an unsupported section")
            }
            Self::UnknownDataMemory => f.write_str("unknown data memory"),
            Self::ReferenceInitializerType => {
                f.write_str("unsupported Wasm reference initializer type")
            }
            Self::UnknownElementTable => f.write_str("unknown element table"),
            _ => unreachable!("`fmt` writes every other refusal"),
        }
    }
}

/// quench-runtime's diagnostic for a function, constant or start entry it does not lower.
pub struct LoweringFailure(Diagnostic);

impl fmt::Display for LoweringFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for LoweringFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LoweringFailure({})", self.0)
    }
}
