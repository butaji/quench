//! The reasons the shared Wasm lowering refuses a module. Each reason is one row of the table
//! below; its message is written once, in that row, and `Display` reads it from there.

use std::fmt;

macro_rules! wasm_unsupported {
    ($( $(#[$meta:meta])* $reason:ident => $message:literal,)*) => {
        /// Why the shared Wasm lowering refuses a function, constant, section or start entry.
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub(crate) enum WasmUnsupported {
            $( $(#[$meta])* $reason,)*
            /// An operator the lowering does not handle, as its `Debug` text.
            Operator(String),
            /// The text of a wasmparser, evaluator or validation error, forwarded unchanged.
            Foreign(String),
        }

        impl fmt::Display for WasmUnsupported {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    $( $(#[$meta])* Self::$reason => f.write_str($message),)*
                    Self::Operator(operator) => {
                        write!(f, "unsupported shared Wasm operator: {operator}")
                    }
                    Self::Foreign(text) => f.write_str(text),
                }
            }
        }
    };
}

wasm_unsupported! {
    MemoryOutOfBounds => "Wasm memory out of bounds",
    BlockArityOverflow => "Wasm block arity exceeds register layout",
    TooManyLocals => "too many Wasm locals",
    UnsupportedStructField => "unsupported Wasm struct field",
    UnsupportedArrayElement => "unsupported Wasm array element",
    TooManyParameters => "too many Wasm parameters",
    TooManyExceptionValues => "too many Wasm exception values",
    TooManyExceptionLocals => "too many Wasm exception locals",
    TooManyCatchValues => "too many Wasm catch values",
    ExtraEnd => "extra Wasm end",
    TypeIndexOutOfBounds => "Wasm type index out of bounds",
    StructInputWindowOverflow => "Wasm struct input window exceeds register layout",
    ResidualTooLarge => "Wasm residual too large",
    OperandStackUnderflow => "Wasm operand stack underflow",
    WriteImmutableGlobal => "write to immutable Wasm global",
    UnsupportedIndirectCallTable => "unsupported indirect-call table type",
    UnsupportedTableDeclaration => "unsupported Wasm table declaration",
    UnsupportedStructDeclaration => "unsupported Wasm struct declaration",
    UnsupportedReferenceCastTarget => "unsupported Wasm reference test/cast target",
    UnsupportedReferenceTarget => "unsupported Wasm reference target",
    UnsupportedExceptionValueType => "unsupported Wasm exception value type",
    UnsupportedElementReferenceType => "unsupported Wasm element reference type",
    UnsupportedConstantOperator => "unsupported Wasm constant expression operator",
    UnsupportedCallableValueType => "unsupported Wasm callable value type",
    UnsupportedArrayFillStorage => "unsupported Wasm array fill storage",
    UnsupportedArrayDeclaration => "unsupported Wasm array declaration",
    #[cfg(test)]
    UnresolvedImport => "unresolved import",
    UnknownTagType => "unknown Wasm tag type",
    UnknownFunctionBody => "unknown Wasm function body",
    TooManyReferenceCallResults => "too many reference-call results",
    TooManyReferenceCallParameters => "too many reference-call parameters",
    TooManyFunctionLocals => "too many locals",
    TooManySignatureFacts => "too many Wasm signature facts",
    TooManyInstanceBindings => "too many Wasm instance bindings",
    TooManyFunctions => "too many Wasm functions",
    TooManyFunctionResults => "too many Wasm function results",
    TooManyElementItems => "too many Wasm element items",
    TooManyConstants => "too many Wasm constants",
    TooManyCatchRegisters => "too many Wasm catch registers",
    TooManyCallResults => "too many Wasm call results",
    TooManyCallParameters => "too many Wasm call parameters",
    SharedOrDescriptorType => "shared Wasm shared or descriptor types",
    SharedContinuationType => "shared Wasm continuation types",
    SharedGcType => "shared Wasm GC types",
    OperatorsAfterFunctionEnd => "operators after Wasm function end",
    OperatorsAfterConstantEnd => "operators after Wasm constant expression end",
    NonNullReferenceConstant => "non-null reference is not a static scalar constant",
    NonDefaultableLocal => "non-defaultable Wasm local",
    #[cfg(test)]
    NoOwner => "no owner",
    MissingStructFields => "missing Wasm struct fields",
    MissingFunctionSignature => "missing Wasm function signature",
    MissingFunctionEnd => "missing Wasm function end",
    MissingFixedArrayElements => "missing Wasm fixed array elements",
    MissingExceptionValues => "missing Wasm exception values",
    MissingConstantEnd => "missing Wasm constant expression end",
    MissingBranchValues => "missing Wasm branch values",
    MissingBlockParameters => "missing Wasm block parameters",
    InvalidStructInitializer => "invalid Wasm struct initializer declaration",
    InvalidStructFieldAccess => "invalid Wasm struct field access",
    InvalidStructField => "invalid Wasm struct field",
    InvalidNullResultContract => "invalid Wasm null result contract",
    InvalidMemoryLimits => "invalid Wasm memory limits",
    InvalidImportIndexDomain => "invalid Wasm import index domain",
    InvalidI31Initializer => "invalid Wasm i31 initializer",
    InvalidConstantGlobalDependency => "invalid Wasm constant global dependency",
    InvalidArraySegmentStorage => "invalid Wasm array segment storage",
    InvalidArrayInitializer => "invalid Wasm array initializer declaration",
    InvalidArrayElementAccess => "invalid Wasm array element access",
    InvalidArrayBulkSource => "invalid Wasm array bulk source",
    InvalidArrayBulkDestination => "invalid Wasm array bulk destination",
    InvalidSimdShuffle => "invalid SIMD shuffle",
    InvalidSimdMemoryLane => "invalid SIMD memory lane",
    InvalidSimdLane => "invalid SIMD lane",
    IncompatibleTableCopyTypes => "incompatible Wasm table copy types",
    IncompatibleElementTableTypes => "incompatible Wasm element and table types",
    IncompatibleArrayElementSegment => "incompatible Wasm array element segment",
    IncompatibleArrayCopyStorage => "incompatible Wasm array copy storage",
    EmbeddedSignatureOwner => "embedded Wasm signature requires a declaration owner",
    TagTypeHasResults => "a Wasm tag type has results",
    TypeHasNoDescriptor => "Wasm type has no descriptor",
    TableIndexOutOfBounds => "Wasm table index out of bounds",
    StructInitializerOwner => "Wasm struct initializer requires a declaration owner",
    StructConstructorDescriptorMismatch => "Wasm struct constructor descriptor mismatch",
    StartFunctionOutOfBounds => "Wasm start function out of bounds",
    StartFunctionType => "Wasm start function must have type [] -> []",
    SignatureMissingFromFinishedPool => "Wasm signature missing from a finished pool",
    OperandStackTooLarge => "Wasm operand stack too large",
    OperandStackRegisterOverflow => "Wasm operand stack exceeds register layout",
    NullInitializerOwner => "Wasm null initializer requires a declaration owner",
    Memory32OffsetOutOfRange => "Wasm memory32 offset out of range",
    LocalOutOfBounds => "Wasm local out of bounds",
    JumpTargetTooLarge => "Wasm jump target too large",
    InitializerOfAnotherType => "Wasm initializer of another type",
    HandlerTargetOutOfBounds => "Wasm handler target out of bounds",
    HandlerStartOutOfBounds => "Wasm handler start out of bounds",
    HandlerEndOutOfBounds => "Wasm handler end out of bounds",
    GlobalOutOfBounds => "Wasm global out of bounds",
    FunctionReferenceOutOfBounds => "Wasm function reference out of bounds",
    FunctionBodyOutsideCode => "Wasm function body outside its code",
    FixedArrayWindowOverflow => "Wasm fixed array window exceeds register layout",
    EntryFunctionOutOfBounds => "Wasm entry function out of bounds",
    ElementTableOutOfBounds => "Wasm element table out of bounds",
    ElementIndexOutOfBounds => "Wasm element index out of bounds",
    DataSegmentOutOfBounds => "Wasm data segment out of bounds",
    DataSegmentIndexOverflow => "Wasm data segment exceeds index domain",
    DataMemoryOutOfBounds => "Wasm data memory index out of bounds",
    CastTargetHasNoDescriptor => "Wasm cast target has no descriptor",
    CallTargetOutOfBounds => "Wasm call target out of bounds",
    CallTargetLayoutOverflow => "Wasm call target exceeds function index layout",
    CallArgumentWindowOverflow => "Wasm call exceeds argument window layout",
    CallArgumentStackUnderflow => "Wasm call argument stack underflow",
    BranchTableTooLarge => "Wasm branch table too large",
    ArrayInitializerOwner => "Wasm array initializer requires a declaration owner",
}

impl From<WasmUnsupported> for String {
    fn from(reason: WasmUnsupported) -> Self {
        reason.to_string()
    }
}
