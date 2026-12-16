//! The route columns of the `opcodes!` table: one enum per classifier family (`staged::protocol_*`,
//! `staged::wasm_*`), whose variants name the family's opcodes and whose `None` is every other row.
//! Each row names its route in every column, and `route_tables!` makes the total `Op` accessors the
//! classifiers match on, so a classifier's match is exhaustive without a wildcard.

/// The class, private-name and function-naming rows of `staged::protocol_classes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProtocolClassRoute {
    DefineField,
    DefineComputedField,
    DefinePrivateField,
    MarkPrivateName,
    CheckPrivate,
    PrivateIn,
    SetFunctionName,
    SetFunctionNameKey,
    SetFunctionDebugName,
    ValidateClassHeritage,
    SuperCallCheck,
    InitializeThis,
    LoadCallee,
    LoadImportMeta,
    None,
}

/// The literal, template, closure and object-construction rows of `staged::protocol_literals`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProtocolLiteralRoute {
    MakeObject,
    MakeArray,
    MakeConstArray,
    MakeClosure,
    MakeObject2,
    MakeObjectLiteral,
    MakeLiteralTemplate,
    CreateRegExpLiteral,
    CacheTemplateObject,
    LoadCachedTemplateObject,
    DefineArrayElement,
    CopyDataProperties,
    DefinePropertyRecord,
    None,
}

/// The local-binding rows of `staged::protocol_owned`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProtocolOwnedRoute {
    LoadLocal,
    StoreVarBinding,
    StoreLocal,
    InitializeTdz,
    ArgumentGet,
    None,
}

/// The by-name, string and iterator rows of `staged::protocol_values`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProtocolValueRoute {
    IteratorCleanupPush,
    IteratorCleanupPop,
    CloneEnv,
    GetAsyncIterator,
    RequireIteratorResult,
    StringConcat,
    StringCaseIndex,
    ResolveName,
    DeleteName,
    LoadResolvedName,
    StoreResolvedName,
    None,
}

/// The Wasm host rows of `staged::protocol_wasm` (`host_steps!`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProtocolWasmRoute {
    WasmArrayCopy,
    WasmArrayFill,
    WasmArrayGet,
    WasmArrayGetS,
    WasmArrayGetU,
    WasmArrayInitData,
    WasmArrayInitElem,
    WasmArrayLen,
    WasmArrayNew,
    WasmArrayNewData,
    WasmArrayNewDefault,
    WasmArrayNewElem,
    WasmArrayNewFixed,
    WasmArraySet,
    WasmArrayGetRaw,
    WasmArraySetRaw,
    WasmAtomicAccess,
    WasmAtomicFence,
    WasmDescriptorCast,
    WasmDescriptorTest,
    WasmExceptionMatch,
    WasmExceptionNew,
    WasmExceptionPayload,
    WasmExternalConversion,
    WasmI31,
    WasmIndirectTarget,
    WasmMemoryInit,
    WasmRefAsNonNull,
    WasmRefCast,
    WasmRefEq,
    WasmRefFunc,
    WasmRefGetDesc,
    WasmRefIsNull,
    WasmRefTest,
    WasmStructGet,
    WasmStructGetS,
    WasmStructGetU,
    WasmStructNew,
    WasmStructNewDefault,
    WasmStructNewDefaultDesc,
    WasmStructNewDesc,
    WasmStructSet,
    WasmStructGetRaw,
    WasmStructSetRaw,
    WasmTableCopy,
    WasmTableFill,
    WasmTableGet,
    WasmTableGrow,
    WasmTableInit,
    WasmTableSet,
    WasmTableSize,
    WasmThrowRef,
    None,
}

/// The atomic rows of `staged::wasm_atomic` (`Atomic::of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WasmAtomicRoute {
    WasmAtomicFence,
    WasmAtomicAccess,
    None,
}

/// The exception rows of `staged::wasm_exception` (`Exception::of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WasmExceptionRoute {
    WasmExceptionNew,
    WasmExceptionMatch,
    WasmExceptionPayload,
    WasmThrowRef,
    None,
}

/// The i32 jump rows of `staged::wasm_jump`: register and immediate comparisons, zero tests, and the add-and-jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WasmJumpRoute {
    CompareRegister,
    CompareImmediate,
    TestZero,
    TestNonZero,
    AddNonZero,
    None,
}

/// The i32 comparison each `WasmJumpRoute::CompareRegister` and `CompareImmediate` row jumps on, named
/// by the `I32BinaryOperator` it is (`staged::wasm_emit`'s `from_compare_route`). `None` is every other row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WasmCompareRoute {
    Equal,
    NotEqual,
    LessSigned,
    LessUnsigned,
    GreaterSigned,
    GreaterUnsigned,
    LessEqualSigned,
    LessEqualUnsigned,
    GreaterEqualSigned,
    GreaterEqualUnsigned,
    None,
}

/// The float rows of `staged::wasm_float`: the select, and the scalar float and conversion operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WasmFloatRoute {
    WasmSelect,
    WasmScalar,
    None,
}

/// The linear-memory rows of `staged::wasm_memory`: the direct scalar accesses, and size, grow, fill and copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WasmMemoryRoute {
    WasmI32Load,
    WasmI64Load,
    WasmF32Load,
    WasmF64Load,
    WasmI32Load8S,
    WasmI32Load8U,
    WasmI32Load16S,
    WasmI32Load16U,
    WasmI64Load8S,
    WasmI64Load8U,
    WasmI64Load16S,
    WasmI64Load16U,
    WasmI64Load32S,
    WasmI64Load32U,
    WasmI32Store,
    WasmI64Store,
    WasmF32Store,
    WasmF64Store,
    WasmI32Store8,
    WasmI32Store16,
    WasmI64Store8,
    WasmI64Store16,
    WasmI64Store32,
    WasmMemoryCopy,
    WasmMemoryFill,
    WasmMemorySize,
    WasmMemoryGrow,
    None,
}
/// The operand shapes of the Wasm host rows, which `Vm::call_out` reads (`staged::protocol_wasm::operands`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WasmOperandRoute {
    WriteAB,
    ReadBC,
    ThrowA,
    ReadB,
    None,
}

/// The route accessors of `Op`, one `match` over every row per column (the rows of `opcodes!`).
macro_rules! route_tables {
    ($($name:ident $pc:ident $pl:ident $po:ident $pv:ident $pw:ident $wa:ident $we:ident $wj:ident $wc:ident $wf:ident $wm:ident $wo:ident;)+) => {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn protocol_class_route(self) -> crate::bytecode::ProtocolClassRoute { match self { $(Self::$name => crate::bytecode::ProtocolClassRoute::$pc,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn protocol_literal_route(self) -> crate::bytecode::ProtocolLiteralRoute { match self { $(Self::$name => crate::bytecode::ProtocolLiteralRoute::$pl,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn protocol_owned_route(self) -> crate::bytecode::ProtocolOwnedRoute { match self { $(Self::$name => crate::bytecode::ProtocolOwnedRoute::$po,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn protocol_value_route(self) -> crate::bytecode::ProtocolValueRoute { match self { $(Self::$name => crate::bytecode::ProtocolValueRoute::$pv,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn protocol_wasm_route(self) -> crate::bytecode::ProtocolWasmRoute { match self { $(Self::$name => crate::bytecode::ProtocolWasmRoute::$pw,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn wasm_atomic_route(self) -> crate::bytecode::WasmAtomicRoute { match self { $(Self::$name => crate::bytecode::WasmAtomicRoute::$wa,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn wasm_exception_route(self) -> crate::bytecode::WasmExceptionRoute { match self { $(Self::$name => crate::bytecode::WasmExceptionRoute::$we,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn wasm_jump_route(self) -> crate::bytecode::WasmJumpRoute { match self { $(Self::$name => crate::bytecode::WasmJumpRoute::$wj,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn wasm_compare_route(self) -> crate::bytecode::WasmCompareRoute { match self { $(Self::$name => crate::bytecode::WasmCompareRoute::$wc,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn wasm_float_route(self) -> crate::bytecode::WasmFloatRoute { match self { $(Self::$name => crate::bytecode::WasmFloatRoute::$wf,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn wasm_memory_route(self) -> crate::bytecode::WasmMemoryRoute { match self { $(Self::$name => crate::bytecode::WasmMemoryRoute::$wm,)+ } }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn wasm_operand_route(self) -> crate::bytecode::WasmOperandRoute { match self { $(Self::$name => crate::bytecode::WasmOperandRoute::$wo,)+ } }
    };
}
pub(crate) use route_tables;
