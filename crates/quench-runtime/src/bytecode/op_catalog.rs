//! The opcode catalog's column types. The `opcodes!` table (`bytecode.rs`) is the one row per
//! opcode, and each fact is a column of it: operand shape, effects, flow, its operation family
//! (`Class`), its semantic source (`Decoder`: the staged operation every tier steps;
//! `GenericStep`: the interpreter's step a lane or a body makes in place) and its orthogonal
//! tier traits (`Traits`). The table expands into `Op::class`, `Op::staged`,
//! `Op::generic_step` and `Op::traits`.
// Catalog helpers the derived-row design no longer asks for are kept beside the columns they
// describe until the compiler path that named them is replaced.
use super::Op;
pub use super::opcode_table::{OPCODE_COUNT, opcode_name};
/// A tier's operation family, declared once by the catalog (`Op::class`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Class {
    Other,
    Move,
    LoadConst,
    WasmFloatBinary32,
    WasmFloatBinary64,
    WasmFloatUnary32,
    WasmFloatUnary64,
    WasmI32AddRegister,
    WasmI32AddImmediate,
    WasmI32SubtractImmediate,
    WasmI32AddJump,
    WasmI32ShiftRightUnsignedAnd,
    WasmI32Unary,
    WasmI64Binary,
    /// `a = b op c` on i64, `c` a signed 16-bit constant and the operator the selector.
    WasmI64BinaryImmediate,
    WasmI64Unary,
    /// The i64 operations over raw registers (`compile::liveness::raw_webs`): their i64
    /// operands and results are machine words, not `Value`s.
    WasmI64BinaryRaw,
    WasmI64BinaryImmediateRaw,
    WasmI64UnaryRaw,
    WasmFloatBinary64Raw,
    WasmFloatUnary64Raw,
    /// A Wasm return of a raw i64 register, which boxes the word where a `Value` cannot hold it.
    WasmReturn64,
    WasmScalarConvert,
    WasmSelect,
    WasmI32Load,
    WasmI32Load8U,
    WasmI32Load16U,
    WasmI32Load16S,
    WasmI32Load8S,
    WasmJumpI32EqualImmediate,
    WasmJumpI32NotEqualImmediate,
    GetField,
    LoadCapture,
    SetIndex,
    GetIndex,
    JumpBinaryFalse,
    LoadThis,
    Nop,
    Jump,
    JumpTrue,
    Unary,
    Return,
    IncDec,
    Binary,
    Call,
    Construct,
    RequireObjectCoercible,
    ToNumeric,
    CallKnown,
    CallMethod,
    ArgumentsLength,
    ArgumentGet,
    Throw,
    Await,
    Yield,
    DefineArrayElement,
    StoreLocalPlain,
    LoadLocalPlain,
    NumericAdd,
    NumericMultiply,
    JumpFalse,
    CloneEnv,
    LoadName,
    WasmFillRegisters,
    WasmMemoryAddress,
    WasmMemorySize,
    WasmMemoryGrow,
    WasmMemoryFill,
    WasmMemoryCopy,
    WasmIndirectTarget,
    WasmRefFunc,
    WasmUnreachable,
    WasmRefGetDesc,
    WasmArrayNewData,
    WasmArrayNewElem,
    WasmArrayNew,
    WasmArrayNewDefault,
    WasmArrayNewFixed,
    WasmDescriptorTest,
    WasmDescriptorCast,
    WasmRefTest,
    WasmRefCast,
    WasmMemoryLoad,
    WasmMemoryStore,
    CallArray,
    CallForwardingArguments,
    CallSpread,
    IteratorCall,
    CallRest,
    RestGet,
    RestLength,
    CheckPrivate,
    CopyDataProperties,
    CreateRegExpLiteral,
    DefineField,
    DefinePrivateField,
    MarkPrivateName,
    ForInNext,
    YieldStar,
    DefinePropertyRecord,
    Delete,
    InitializeTdz,
    GetIterator,
    IteratorClose,
    CloseScope,
    IteratorCleanupPop,
    IteratorCleanupPush,
    LoadCallee,
    LoadEnvLocal,
    LoadLocal,
    LoadNameCall,
    LoadNameTypeof,
    MakeArray,
    MakeClosure,
    MakeConstArray,
    MakeObject,
    MakeObject2,
    MakeObjectLiteral,
    PrivateIn,
    SetFunctionName,
    AppendArray,
    RequireIteratorResult,
    StoreCapture,
    StoreEnvLocal,
    StoreLocal,
    StoreName,
    StoreVarBinding,
    StringCaseIndex,
    SuperConstArrayObject2,
    ToPropertyKey,
    ForInStart,
    WasmBranchTable,
    WasmGlobalGet,
    WasmGlobalSet,
    WasmInstanceBinding,
    WasmJumpI32NonZero,
    WasmJumpI32Zero,
    WasmSimd,
    WasmSimdShuffle,
    WasmTableSize,
    WasmTableGet,
    WasmTableSet,
    WasmTableGrow,
    WasmTableFill,
    WasmTableCopy,
    WasmTableInit,
    WasmMemoryInit,
    WasmSegmentDrop,
    TierPrologue,
    BodyEntry,
    CountedLoop,
}

/// The spread or super call row an opcode is (`staged::spread`): how its window passes the arguments,
/// a `Construct` that may be a super construction, or no such row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpreadRoute {
    /// `CallSpread`: the window's iterable, spread.
    Iterable,
    /// `CallRest`: a rest parameter's view, spread.
    Rest,
    /// `CallArray`: one array of the arguments.
    Array,
    /// `Construct`: a super construction when its instruction says so.
    SuperConstruct,
    /// Any other row.
    Other,
}

/// The receiver a method call row takes (`staged::forms`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MethodReceiver {
    /// `CallMethod`: the receiver register.
    Register,
    /// `CallThisMethod`: the frame's `this`, through the site's receiver path.
    This,
    /// Any other row.
    Other,
}

/// The allocation a literal row makes (`staged::allocation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllocationRoute {
    Empty,
    Array,
    ObjectPair,
    ObjectLiteral,
    Closure,
    Concat,
    RegExp,
    ConstArray,
    Template,
    /// Any other row.
    Other,
}

/// The decoder of an opcode's staged operation (`Operation::decode`): the one column that
/// says which opcodes have a staged operation and which family builds it. An opcode with no
/// decoder is the interpreter's hand path alone (a tier leaves at its exact PC).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decoder {
    /// A register move, a constant, a jump, a return or a suspension (`await`, `yield`, `yield*`).
    Flow,
    /// A frame local's load or store.
    Local,
    /// A value step the words decide (`Binary`, `ToPropertyKey`, `JumpBinaryFalse`).
    Generic,
    /// A counted numeric `for` loop's preparation or step over its window (`staged::counted_loop`).
    CountedLoop,
    /// A value, `this` or capture operation.
    Value,
    /// A named field read, a named field store or `delete`.
    Property,
    /// An indexed element read or write.
    Element,
    /// A call or a construction through its forms.
    Call,
    /// An environment, global, iteration or spread operation.
    Names,
    /// A by-name read decoded under a tier's proof of the global it names
    /// (`Operation::decode_load_name`), so `Operation::decode` has none.
    Proved,
    /// A literal's allocation (`Operation::Allocate` over `Allocation`) or an array literal's
    /// element definition (`Operation::DefineElement`), decoded by `Operation::decode_literal`
    /// under the tier's proof of the allocation, so `Operation::decode` has none.
    Literal,
    /// A Wasm i32 or i64 register or immediate operator (`staged::wasm_int`).
    WasmInt,
    /// The float and conversion operators of Wasm (`staged::wasm_float`): the scalar operators a
    /// `WasmFloat` record names, with `WasmSelect` as its word copy.
    WasmFloat,
    /// A Wasm i32 conditional jump or fused add-and-jump: int32 operands, and an edge the row
    /// answers (`staged::WasmJump`).
    WasmJump,
    /// The Wasm instance's state: a global's load and store, and the fill of a register window
    /// with one constant (`staged::wasm_state`).
    WasmState,
    /// A Wasm direct load or store of the function's memory (`staged::wasm_access`).
    WasmMemory,
    /// A Wasm SIMD operator or byte shuffle on the lane's vector registers (`staged::wasm_simd`).
    WasmVector,
    /// A row only the lane's frame answers, which the plan does not decode (`Operation::decode_lane`):
    /// a string-case index and an `await` the lane suspends.
    Lane,
}

/// An opcode's general step a lane or a body makes in place, by one helper of the
/// interpreter's own definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenericStep {
    /// A body's helper only: it may replace the frame's environment, which the lane's own
    /// dispatch caches (the scope, operator, constant, name, literal, element, field and class steps).
    Body,
    /// The lane makes it in place: it reads and writes only the frame, its registers and heap
    /// values, and continues or throws.
    Lane,
    /// `Lane`, and a call-out row (`Operation::call_out`) whose result the lane writes back
    /// to its frame (`Vm::call_out`).
    LaneResult,
}

/// The step of an activation's own variables an opcode makes, over the `VarOwner` that runs it
/// (`Vm::owner_step`): a frame in the interpreter, the window of a frameless activation in a lane's body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnedStep {
    LoadLocal,
    StoreLocal,
    InitializeTdz,
    StoreEnvLocal,
    LoadCapture,
    StoreCapture,
    LoadName,
    LoadNameCall,
    LoadNameTypeof,
    StoreName,
}

/// The step an opcode makes over operand values read from registers and constants, which an
/// activation with no frame of its own makes as a frame does (`Vm::binary`, `Vm::unary`,
/// `Vm::binary_truthy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueStep {
    Binary,
    Unary,
    CompareJump,
}

/// Orthogonal tier traits of an opcode, each declared once by the catalog.
#[derive(Clone, Copy, PartialEq, Eq)]
/// Two words: the first 128 traits, then the rest (`Self(0, 1 << n)`).
pub struct Traits(pub(crate) u128, pub(crate) u64);

mod traits;

pub use super::denotation::JsDenotation;

/// Direct opcode predicates the runtime paths use: a catalog-generated projection with no
/// table load (unlike `Op::class()`), for per-instruction loops.  // AUDIT(TOD-2539 #35) open work order (do it, then delete this comment; never delete it unfixed): Generate these predicates from the opcodes! trait columns in this catalog; delete the hand-listed `is_x => X` table below. `is_return` is already generated from its trait column.
impl Op {
    /// Completes the activation, returning its register A (`Traits::RETURN_VALUE`, carried by `Return` alone).
    #[inline]
    pub const fn is_return(self) -> bool {
        self.traits().has(Traits::RETURN_VALUE)
    }
}

macro_rules! op_predicates {
    ($($method:ident => $($op:ident)|+),+ $(,)?) => {
        impl Op { $(
            #[inline] pub const fn $method(self) -> bool { matches!(self, $(Op::$op)|+) }
        )+ }
    };
}
op_predicates! {
    is_get_field => GetField,
    is_binary => Binary,
    is_move => Move,
    is_get_index => GetIndex,
    is_set_index => SetIndex,
    is_for_in_start => ForInStart,
    is_for_in_next => ForInNext,
    is_get_enumerated => GetEnumerated,
    is_make_object => MakeObject,
    is_define_field => DefineField,
    is_unary => Unary,
    is_load_const => LoadConst,
    is_load_capture => LoadCapture,
    is_jump_binary_false => JumpBinaryFalse,
    is_jump => Jump,
    is_inc_dec => IncDec,
    is_load_this => LoadThis,
    is_nop => Nop,
    is_call => Call,
    is_call_known => CallKnown,
    is_throw => Throw,
    is_wasm_ref_cast => WasmRefCast,
    is_set_field => SetField,
    is_define_array_element => DefineArrayElement,
    is_string_case_index => StringCaseIndex,
    is_construct => Construct,
    is_wasm_memory_address => WasmMemoryAddress,
}

#[cfg(test)]
mod class_table_tests;

#[cfg(test)]
mod raw_number_tests;
