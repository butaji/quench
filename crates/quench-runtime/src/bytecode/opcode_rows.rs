//! The opcode catalog: the `Op` enum with its row tables, representative opcodes, and the table invariants.

use super::*;

representative! {
    FIELD_READ => GetField,
    CALL_ROW => Call,
    CONSTRUCT_ROW => Construct,
    RETURN_ROW => Return,
    UNARY_ROW => Unary,
    BINARY_ROW => Binary,
    WASM_F64_UNARY_ROW => WasmFloatUnary64,
    PRIVATE_FIELD_DEFINE => DefinePrivateField,
    PRIVATE_NAME_MARK => MarkPrivateName,
    PRIVATE_CHECK => CheckPrivate,
    PRIVATE_IN => PrivateIn,
    PROPERTY_RECORD_DEFINE => DefinePropertyRecord,
    FIELD_DEFINE => DefineField,
    COPY_DATA_PROPERTIES => CopyDataProperties,
    CALL_ARRAY => CallArray,
    CALL_SPREAD => CallSpread,
    DELETE_ROW => Delete,
    FORWARDED_CALL => CallForwardingArguments,
    OBJECT_ROW => MakeObject,
    OBJECT_PAIR => MakeObject2,
    OBJECT_LITERAL_ROW => MakeObjectLiteral,
    SUPER_CONST_ARRAY_OBJECT => SuperConstArrayObject2,
    TIER_PROLOGUE => TierPrologue,
    BODY_ENTRY => BodyEntry,
}

/// A heap read or write that may throw: its getter, setter, proxy trap or conversion may run guest code.
pub(super) const READ_THROW: Effects = Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::CALLS_JS);
pub(super) const WRITE_THROW: Effects = Effects::WRITES_HEAP.union(Effects::MAY_THROW).union(Effects::CALLS_JS);
pub(super) const CALL_EFFECT: Effects = READ_THROW.union(Effects::WRITES_HEAP);
/// A closure's construction: a call's reads and writes, but it runs no guest code.
pub(super) const CLOSURE_EFFECT: Effects = Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW);

opcodes!($;
    Nop => Effects::PURE; layout Scalar; meaning Unused; js Noop; class Nop; staged Flow; traits LEAF_VALUE SCALAR_REGION FRAME_ONLY NO_OP NO_STEP, @ Register, @ fields(Unused, Unused, Unused),
    CloneEnv => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning EnvironmentCloneIndex; class CloneEnv; staged Names; step Body; traits NAME_OPERATION ENVIRONMENT_CLONE ENVIRONMENT_CAPTURE ROW_HANDLER, @ Register, @ fields(Unused, Unused, Unused),
    Wide => Effects::PURE; layout Scalar; meaning WideInstructionIndex; traits NO_STEP, @ Register, @ fields(WideIndexChunk, WideIndexChunk, WideIndexChunk),
    LoadConst => Effects::ALLOCATES; layout Scalar; meaning ConstantIndex; js LoadConst; class LoadConst; staged Flow; step Body; traits WASM_LOWERED LEAF_VALUE INLINABLE ACTIVATION_FREE SCALAR_REGION LIFETIME_SAFE REMOVABLE_WHEN_DEAD CONSTANT_LOAD DEFINES_LOOP_RESULT, @ Register, @ fields(ResultRegister, Unused, Unused),
    LoadLocal => Effects::PURE; layout Scalar; meaning LocalSlot; class LoadLocal; staged Local; step Body; owned LoadLocal; traits WASM_LOWERED ROW_HANDLER ACTIVATION_FREE FRAME_LOCAL_LOAD RELOCATABLE_LOCAL LOCAL_BINDING_LOAD FRAME_SLOT_READ CHECKED_LOCAL ACCESSES_LOCAL_SLOT LOCAL_SLOT_LOAD, @ Register, @ fields(ResultRegister, NumericLocalTarget, NumericLocalStoreMarker),
    StoreLocal => Effects::PURE; layout Scalar; meaning LocalSlot; class StoreLocal; staged Local; step Body; owned StoreLocal; traits WASM_LOWERED ROW_HANDLER ACTIVATION_FREE FRAME_LOCAL_STORE LOCAL_BINDING_STORE RELOCATABLE_LOCAL LOCAL_SLOT_STORE CHECKED_LOCAL LANE_WRITES_RESULT ACCESSES_LOCAL_SLOT STORES_LOCAL_SLOT, @ Register, @ fields(Register, OptionalRegister, BooleanFlag),
    StoreVarBinding => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning LocalSlot; class StoreVarBinding; staged Names; step Body; traits NAME_OPERATION BINDING_FORM IMPLICIT_BINDING_UPDATE STORES_VAR_BINDING, @ Register, @ fields(Register, Unused, Unused),
    LoadEnvLocal => Effects::READS_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning LocalSlot; class LoadEnvLocal; staged Names; step Body; owned LoadLocal; traits ENV_LOCAL_LOAD ENV_LOCAL_ACCESS ROW_HANDLER BOXED_RESULT ACCESSES_LOCAL_SLOT DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE CAPTURES_FRAME_SLOTS LOCAL_SLOT_LOAD, @ Register, @ fields(ResultRegister, Unused, Unused),
    StoreEnvLocal => Effects::WRITES_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning LocalSlot; class StoreEnvLocal; staged Names; step Body; owned StoreEnvLocal; traits ENV_LOCAL_STORE ENV_LOCAL_ACCESS LOCAL_SLOT_STORE ROW_HANDLER ACCESSES_LOCAL_SLOT STORES_LOCAL_SLOT CAPTURES_FRAME_SLOTS, @ Register, @ fields(Register, OptionalRegister, BooleanFlag),
    LoadCapture => Effects::READS_HEAP.union(Effects::ALLOCATES); layout CaptureDepthAndSlot; js CapturedValue; class LoadCapture; staged Value; step Body; owned LoadCapture; traits ROW_HANDLER BOXED_RESULT INLINABLE CAPTURE_LOAD CAPTURE_ACCESS READS_VARIABLE DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE, @ Register, @ fields(ResultRegister, Unused, Unused),
    StoreCapture => Effects::WRITES_HEAP.union(Effects::ALLOCATES); layout CaptureDepthAndSlot; class StoreCapture; staged Value; step Body; owned StoreCapture; traits ROW_HANDLER CAPTURE_STORE CAPTURE_ACCESS LOWERS_IN_LOOP, @ Register, @ fields(Register, Unused, Unused),
    LoadName => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class LoadName; staged Proved; step Body; owned LoadName; traits BOXED_RESULT UNIT_REWRITTEN NAME_LEAF NAME_OPERATION GLOBAL_NAME_ACCESS NAME_LOAD BY_NAME_ACCESS ROW_HANDLER DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE, @ Register, @ fields(ResultRegister, Unused, CacheSiteIndex),
    LoadNameCall => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class LoadNameCall; staged Proved; step Body; owned LoadNameCall; traits NAME_OPERATION CALL_LINK GLOBAL_NAME_ACCESS NAME_LOAD BY_NAME_ACCESS ROW_HANDLER NAME_LOAD_CALL, @ Register, @ fields(ResultRegister, WriteRegister, CacheSiteIndex),
    LoadNameTypeof => Effects::READS_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class LoadNameTypeof; staged Names; step Body; owned LoadNameTypeof; traits NAME_OPERATION GLOBAL_NAME_ACCESS NAME_LOAD BY_NAME_ACCESS DISTANT_PRODUCER ROW_HANDLER NAME_LOAD_TYPEOF, @ Register, @ fields(ResultRegister, Unused, CacheSiteIndex),
    ResolveName => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; staged Names; step LaneResult; traits NAME_OPERATION BINDING_FORM BY_NAME_ACCESS ROW_HANDLER NAME_RESOLVE SCOPE_BINDING_READ, @ Register, @ fields(ResultRegister, BooleanFlag, CacheSiteIndex),
    LoadResolvedName => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; staged Names; step Body; traits NAME_OPERATION BINDING_FORM SCOPE_BINDING_READ, @ Register, @ fields(ResultRegister, Register, BooleanFlag),
    DeleteName => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; staged Names; step Body; traits NAME_OPERATION BINDING_FORM BY_NAME_ACCESS IMPLICIT_BINDING_UPDATE, @ Register, @ fields(ResultRegister, Unused, Unused),
    StoreName => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class StoreName; staged Names; step Body; owned StoreName; traits NAME_OPERATION GLOBAL_NAME_ACCESS NAME_STORE BY_NAME_ACCESS ROW_HANDLER LANE_WRITES_RESULT, @ Register, @ fields(Register, BooleanFlag, CacheSiteIndex),
    // `imm` is the declaration index of a script-top-level lexical (`global_declarations.lexical`); each
    // falls back to the by-name operation of its atom when the binding is not yet initialized.
    LoadGlobalLexical => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning GlobalLexicalIndex; staged Names; step Body; traits ROW_HANDLER BOXED_RESULT UNIT_REWRITTEN, @ Register, @ fields(ResultRegister, Unused, CacheSiteIndex),
    StoreGlobalLexical => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning GlobalLexicalIndex; staged Names; step Body; traits ROW_HANDLER, @ Register, @ fields(Register, BooleanFlag, CacheSiteIndex),
    StoreResolvedName => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; staged Names; step Lane; traits NAME_OPERATION BINDING_FORM ROW_HANDLER IMPLICIT_BINDING_UPDATE SLOPPY_STORE, @ Register, @ fields(Register, Register, Unused),
    StoreResolvedNameStrict => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; staged Names; step Lane; traits NAME_OPERATION BINDING_FORM ROW_HANDLER IMPLICIT_BINDING_UPDATE STRICT_STORE, @ Register, @ fields(Register, Register, Unused),
    LoadThis => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class LoadThis; staged Value; traits UNIT_REWRITTEN THIS_LEAF ROW_HANDLER BOXED_RESULT LOWERS_IN_LOOP CARRIES_BOXED_VALUE, @ Register, @ fields(ResultRegister, Unused, Unused),
    LoadCallee => Effects::ALLOCATES; layout Scalar; meaning Unused; class LoadCallee; staged Value; step Body; traits DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, Unused, Unused),
    LoadImportMeta => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; step Body, @ Register, @ fields(ResultRegister, Unused, Unused),
    MakeClosure => CLOSURE_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning ClosureFunctionIndex; class MakeClosure; staged Literal; step Body; traits MAKES_CLOSURE ENVIRONMENT_CAPTURE ROW_HANDLER CAPTURES_FRAME_SLOTS, @ Register, @ fields(ResultRegister, Unused, Unused),
    MakeArray => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning ArrayLength; class MakeArray; staged Literal; step Body; traits WASM_LOWERED ARRAY_MAKE DISTANT_PRODUCER ROW_HANDLER ALLOCATES, @ Register, @ fields(ResultRegister, BooleanFlag, BooleanFlag),
    MakeConstArray => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning ConstantIndex; class MakeConstArray; staged Literal; step Body; traits CONST_ARRAY_OBJECT2_HEAD DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, ElementCount, Unused),
    // `a` = the position among the `b` string constants from `imm` of the first strictly equal
    // to register `c`, or `b` when none is: a string `switch`'s case selector, which a
    // `WasmBranchTable` follows.
    StringCaseIndex => Effects::ALLOCATES; layout Scalar; meaning ConstantIndex; class StringCaseIndex; staged Lane; step Body; traits ROW_HANDLER ROW_ONLY, @ Register, @ fields(ResultRegister, ElementCount, Register),
    // `a` = the slot among the `b` dense int labels from `imm` the discriminant `c` names, when it is an
    // integral double in the run, else `b`: an int `switch`'s jump table index.
    IntCaseIndex => Effects::PURE; layout Scalar; meaning IntCaseMinimum; staged Generic; traits ROW_HANDLER, @ Register, @ fields(ResultRegister, ElementCount, Register),
    MakeLiteralTemplate => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning LiteralTemplateIndex; staged Literal; step Body; traits DISTANT_PRODUCER, @ Register, @ fields(ResultRegister, Unused, Unused),
    MakeObject => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning Unused; js ObjectAllocation; class MakeObject; staged Literal; step Body; traits OBJECT_MAKE DISTANT_PRODUCER ROW_HANDLER ALLOCATES, @ Register, @ fields(ResultRegister, Unused, Unused),
    MakeObject2 => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning ObjectSiteIndex; class MakeObject2; staged Literal; step Body; traits RETURNING_OBJECT FRAME_RETURNABLE CONST_ARRAY_OBJECT2_TAIL PAIR_LITERAL_MAKE ROW_HANDLER ALLOCATES, @ Returnable, @ fields(ResultRegister, Register, Register),
    MakeObjectLiteral => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning ObjectSiteIndex; class MakeObjectLiteral; staged Literal; step Body; traits RETURNING_OBJECT_LITERAL FRAME_RETURNABLE WINDOW_LITERAL_MAKE DISTANT_PRODUCER ROW_HANDLER ALLOCATES, @ Returnable, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    SuperConstArrayObject2 => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning SuperinstructionIndex; class SuperConstArrayObject2; staged Literal; step Body; traits RETURNING_LITERAL FRAME_RETURNABLE FUSED_CONST_ARRAY_OBJECT2 ROW_HANDLER, @ Returnable, @ fields(ResultRegister, Unused, Unused),
    GetIterator => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class GetIterator; staged Names; step LaneResult; traits ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    GetAsyncIterator => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; step Body; traits ROW_HANDLER ROW_ONLY, @ Register, @ fields(ResultRegister, Register, Unused),
    CreateRegExpLiteral => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning RegExpLiteralSiteIndex; class CreateRegExpLiteral; staged Literal; step Body; traits DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, OptionalReadRegister, Unused),
    IteratorClose => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class IteratorClose; staged Names; step LaneResult; traits ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    // ArrayAccumulation past a literal's static prefix: `length` elisions, then the optional
    // value (iterated when the flag marks a spread), appended at the array's length.
    AppendArray => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning ArrayLength; class AppendArray; staged Names; step LaneResult; traits ROW_HANDLER ARRAY_APPEND, @ Register, @ fields(Register, OptionalReadRegister, BooleanFlag),
    RequireObjectCoercible => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class RequireObjectCoercible; staged Value; traits ROW_HANDLER INLINABLE LIFETIME_SAFE INDEXED_RECEIVER LOWERS_IN_LOOP, @ Register, @ fields(Unused, Register, Unused),
    RequireIteratorResult => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class RequireIteratorResult; staged Value; step Lane; traits ROW_HANDLER, @ Register, @ fields(BooleanFlag, Register, Unused),
    // Reads the frame's `this` binding and continues or throws: a lane step in place
    // (`lane_general_step`) where the lane runs the derived constructor's frame.
    SuperCallCheck => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; step Lane; traits NAME_OPERATION CALL_LINK BINDING_FORM SUPER_CALL_CHECK IMPLICIT_BINDING_UPDATE, @ Register, @ fields(Unused, Unused, Unused),
    IteratorCleanupPush => Effects::CONTROL.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class IteratorCleanupPush; staged Names; step Lane; traits ROW_HANDLER ROW_ONLY LANE_WRITES_RESULT, @ Register, @ fields(Register, Register, Unused),
    IteratorCleanupPop => Effects::CONTROL.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class IteratorCleanupPop; staged Names; step Lane; traits ROW_HANDLER ROW_ONLY LANE_WRITES_RESULT, @ Register, @ fields(Unused, Unused, Unused),
    // `a` = the next key of the for-in state `b` (`Vm::for_in_next`) that is still an enumerable property; to `imm` once none is left.
    ForInNext => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning JumpTarget; flow ConditionalJump; class ForInNext; staged Names; step Lane; traits LANE_LOOP_EXIT ROW_ONLY, @ Register, @ fields(ResultRegister, Register, Unused),
    // `a` = the for-in state over `b` (`Vm::for_in_start`): its key snapshot, at the first key.
    ForInStart => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class ForInStart; staged Names; step LaneResult; traits ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    GetEnumerated => READ_THROW.union(Effects::ALLOCATES); layout RegisterPair; staged Names; step Lane; traits BOXED_RESULT ROW_HANDLER LANE_WRITES_RESULT, @ Register, @ fields(ResultRegister, Register, Register),
    SetFunctionName => Effects::WRITES_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class SetFunctionName; staged Names; step Lane; traits ROW_HANDLER, @ Register, @ fields(Register, Unused, CacheSiteIndex),
    SetFunctionNameKey => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning FunctionNamePrefix; staged Names; step Lane; traits FUNCTION_NAME_KEY_SET ROW_HANDLER, @ Register, @ fields(Register, Register, Unused),
    InitializeTdz => Effects::PURE; layout Scalar; meaning LocalSlot; class InitializeTdz; staged Local; step Body; owned InitializeTdz; traits TDZ_INITIALIZE ROW_HANDLER CHECKED_LOCAL LANE_WRITES_RESULT ACCESSES_LOCAL_SLOT, @ Register, @ fields(Unused, Unused, Unused),
    Await => READ_THROW.union(Effects::CONTROL).union(Effects::ALLOCATES); layout Scalar; meaning Unused; class Await; staged Flow; traits SUSPENDS SUSPENSION_POINT, @ Register, @ fields(ResultRegister, Register, Unused),
    Yield => READ_THROW.union(Effects::CONTROL).union(Effects::ALLOCATES); layout Scalar; meaning Unused; class Yield; staged Flow; traits SUSPENDS SUSPENSION_POINT, @ Register, @ fields(ResultRegister, Register, Unused),
    YieldStar => READ_THROW.union(Effects::CONTROL).union(Effects::ALLOCATES); layout RegisterPair; class YieldStar; staged Flow; traits SUSPENSION_POINT SUSPENDS DEFINES_REGISTER_PAIR, @ RegisterReadWrite, @ fields(ResultRegister, Register, ReadWriteRegister),
    GetField => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning FieldLookup; js GetField; class GetField; staged Property; step Body; traits BOXED_RESULT FIELD_LEAF RETURNING_FIELD INLINABLE FRAME_RETURNABLE ROW_ONLY DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE, @ ReturnableAndThis, @ fields(ResultRegister, FieldBase, FieldLookupCacheSiteIndex),
    GetIndex => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class GetIndex; staged Element; step Body; traits WASM_LOWERED BOXED_RESULT INLINABLE ELEMENT_ACCESS LIFETIME_SAFE ELEMENT_LOAD INDEXED_RECEIVER DISTANT_PRODUCER ROW_ONLY LANE_WRITES_RESULT DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE READS_VALUES, @ Register, @ fields(ResultRegister, NumericIndexOperand, NumericIndexOperand),
    ToPropertyKey => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class ToPropertyKey; staged Generic; step LaneResult; traits PROPERTY_KEY_CONVERT DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    ToNumeric => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class ToNumeric; staged Value; traits ROW_HANDLER INLINABLE LIFETIME_SAFE DISTANT_PRODUCER ROW_ONLY DEFINES_LOOP_RESULT READS_VALUES, @ Register, @ fields(ResultRegister, Register, Unused),
    CopyDataProperties => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class CopyDataProperties; staged Names; step Lane, @ Register, @ fields(Register, Register, Register),
    MarkPrivateName => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class MarkPrivateName; staged Names; step Lane; traits PRIVATE_NAME_MARK INSTANCE_ELEMENT_DEFINE, @ Register, @ fields(Unused, Register, Register),
    DefinePrivateField => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class DefinePrivateField; staged Names; step Lane; traits PRIVATE_FIELD_DEFINE INSTANCE_ELEMENT_DEFINE, @ Register, @ fields(Register, Register, Register),
    SetField => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; js FieldStore; staged Property; step Body; traits INLINABLE SLOPPY_STORE FIELD_STORE OBJECT_FIELD_STORE NAMED_FIELD_WRITE ROW_ONLY, @ Register, @ fields(Register, Register, CacheSiteIndex),
    DefineComputedField => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; step Lane; traits COMPUTED_FIELD_DEFINE INSTANCE_ELEMENT_DEFINE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    SetThisField => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; staged Property; step Body; traits THIS_RECEIVER INLINABLE THIS_FIELD_SINK SLOPPY_STORE FIELD_STORE THIS_FIELD_STORE ROW_ONLY, @ Register, @ fields(Register, Unused, CacheSiteIndex),
    SetIndex => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class SetIndex; staged Element; step Body; traits INLINABLE ELEMENT_ACCESS LIFETIME_SAFE ELEMENT_STORE SLOPPY_ELEMENT_STORE SLOPPY_STORE INDEXED_RECEIVER ROW_ONLY LOWERS_IN_LOOP READS_VALUES, @ Register, @ fields(Register, Register, Register),
    SetIndexStrict => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class SetIndex; staged Element; step Body; traits INLINABLE ELEMENT_ACCESS LIFETIME_SAFE ELEMENT_STORE STRICT_STORE INDEXED_RECEIVER ROW_ONLY LOWERS_IN_LOOP READS_VALUES, @ Register, @ fields(Register, Register, Register),
    DefineArrayElement => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning ArrayIndex; class DefineArrayElement; staged Literal; step Lane; traits WASM_LOWERED ROW_HANDLER LANE_WRITES_RESULT LOWERS_IN_LOOP, @ Register, @ fields(Register, Register, Unused),
    Binary => super::operator_rows::BINARY_ARITHMETIC.effects; layout Scalar; meaning BinaryOperator; js NumericBinary; class Binary; staged Generic; step Body; value Binary; traits ARITHMETIC_BINARY BINARY_RESULT LEAF_BINARY RETURNING_BINARY INLINABLE ACTIVATION_FREE LIFETIME_SAFE CONST_ARRAY_OBJECT2_OPERAND DISTANT_PRODUCER ROW_HANDLER DEFINES_LOOP_RESULT RAW_NUMBER_RESULT, @ NumericReturnable, @ fields(ResultRegister, Operand, Operand),
    IncDec => super::operator_rows::INC_DEC.effects; layout Scalar; meaning BooleanFlag; class IncDec; staged Value; traits ROW_HANDLER LEAF_VALUE INLINABLE SCALAR_REGION LIFETIME_SAFE INCREMENT_UPDATE ROW_ONLY DEFINES_LOOP_RESULT READS_VALUES, @ Register, @ fields(ResultRegister, Register, Unused),
    Unary => super::operator_rows::UNARY.effects; layout Scalar; meaning UnaryOperator; js NumericUnary; class Unary; staged Value; step Body; value Unary; traits LEAF_VALUE RETURNING_UNARY INLINABLE ACTIVATION_FREE FRAME_RETURNABLE LIFETIME_SAFE ROW_ONLY ROW_HANDLER DEFINES_LOOP_RESULT READS_VALUES RAW_NUMBER_RESULT, @ Returnable, @ fields(ResultRegister, Register, BooleanFlag),
    // `a` = ToString of each register of the window `b` of `c` registers, concatenated in
    // order: a template literal's string (ECMA-262 13.15.5.1), made at once.
    StringConcat => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; js StringConcatenation; staged Literal; step Body; traits STRING_CONCAT INLINABLE DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    Delete => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class Delete; staged Property; step Body; traits SLOPPY_STORE, @ Register, @ fields(ResultRegister, Register, Register),
    DeleteStrict => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class Delete; staged Property; step Body; traits STRICT_STORE, @ Register, @ fields(ResultRegister, Register, Register),
    CheckPrivate => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class CheckPrivate; staged Names; step Lane; traits PRIVATE_BRAND_CHECK, @ Register, @ fields(Register, Unused, Unused),
    PrivateIn => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; class PrivateIn; staged Names; step Lane; traits DISTANT_PRODUCER, @ Register, @ fields(ResultRegister, Register, Unused),
    Move => Effects::PURE; layout Scalar; meaning Unused; js Move; class Move; staged Flow; traits WASM_LOWERED LEAF_VALUE INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE REGISTER_COPY REMOVABLE_WHEN_DEAD REGISTER_ROW DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE READS_VALUES, @ Register, @ fields(ResultRegister, Register, Unused),
    Call => CALL_EFFECT.union(Effects::ALLOCATES); layout CallWindowWithEvalFlags; flow Call; class Call; staged Call; traits WASM_LOWERED UNIT_REWRITTEN INLINABLE FRAME_RETURNABLE CALL_LINK PLAIN_CALL CALL_INVOKE ORDINARY_CALL CALLS_POSITIONAL MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Register),
    CallArray => CALL_EFFECT.union(Effects::ALLOCATES); layout SingleArgumentCallWindowWithEvalFlags; flow Call; class CallArray; staged Names; traits CALL_LINK ORDINARY_CALL MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Register),
    CallSpread => CALL_EFFECT.union(Effects::ALLOCATES); layout SingleArgumentCallWindowWithEvalFlags; flow Call; class CallSpread; staged Names; traits CALL_LINK SPREAD_CALL MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Register),
    // `a` = the iterator's `next` in register A (state at A+1, control at A+2); `b` results are
    // written to registers A+4 onward, missing ones nil. Multi-result return of the call machinery.
    IteratorCall => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning Unused; flow Call; class IteratorCall; staged Names; traits MAKES_CALL, @ Register, @ fields(Register, ElementCount, Unused),
    // Calls `__close(value, err)` for the registers of the window `c` from `b` (`c` registers), in reverse
    // order, with `err` in register `a` (nil on normal scope exit). Replaces one close call per slot.
    CloseScope => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class CloseScope; staged Names; step Body; traits MAKES_CALL, @ Register, @ fields(Register, RegisterWindowBase, RegisterCount),
    CallKnown => CALL_EFFECT.union(Effects::ALLOCATES); layout CallWindow; flow Call; class CallKnown; staged Call; traits WASM_LOWERED CALL_LINK, @ Returnable, @ fields(ResultRegister, FunctionIndex, Unused),
    CallMethod => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning MethodSiteIndex; flow Call; class CallMethod; staged Call; traits CALL_LINK MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Unused),
    CallThisMethod => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning MethodSiteIndex; flow Call; staged Call; traits THIS_RECEIVER CALL_LINK, @ Returnable, @ fields(ResultRegister, Unused, Unused),
    Construct => CALL_EFFECT.union(Effects::ALLOCATES); layout ConstructCountAndFlags; flow Call; class Construct; staged Call; traits UNIT_REWRITTEN INLINABLE FRAME_RETURNABLE CALL_LINK CONSTRUCTION ALLOCATES, @ Returnable, @ fields(ResultRegister, Register, ConstructArguments),
    Jump => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow Jump; js Jump; class Jump; staged Flow; traits WASM_LOWERED LEAF_JUMP INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE UNCONDITIONAL_JUMP REGISTER_ROW LOWERS_IN_LOOP, @ Register, @ fields(Unused, Unused, Unused),
    JumpFalse => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; class JumpFalse; staged Flow; traits LEAF_JUMP INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE JUMPS_ON_FALSE REGISTER_ROW CONDITIONAL_JUMP, @ Register, @ fields(Register, BooleanFlag, Unused),
    JumpBinaryFalse => READ_THROW.union(Effects::CONTROL).union(Effects::ALLOCATES); layout Scalar; meaning JumpTarget; flow ConditionalJump; class JumpBinaryFalse; staged Generic; step Body; value CompareJump; traits LEAF_BINARY INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE FUSED_BINARY_JUMP ROW_ONLY CONDITIONAL_JUMP READS_VALUES, @ Register, @ fields(BinaryOperator, Operand, Operand),
    Return => Effects::CONTROL.union(Effects::ALLOCATES); layout Scalar; meaning Unused; flow Terminal; js Return; class Return; staged Flow; traits WASM_LOWERED UNIT_REWRITTEN LEAF_VALUE INLINABLE ACTIVATION_FREE SCALAR_REGION RETURN_VALUE RETURN_FAMILY ROW_ONLY LOWERS_IN_LOOP, @ Register, @ fields(Register, BooleanFlag, Unused),
    Throw => Effects::MAY_THROW.union(Effects::CONTROL).union(Effects::ALLOCATES); layout Scalar; meaning Unused; flow Terminal; class Throw; staged Flow; step Body; traits UNIT_REWRITTEN INLINABLE RAISES ROW_ONLY, @ Register, @ fields(Register, Unused, Unused),
    NumericAdd => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AdditionOperator; js NumericBinary; class NumericAdd; staged Generic; traits ARITHMETIC_BINARY LEAF_BINARY INLINABLE ACTIVATION_FREE LIFETIME_SAFE DISTANT_PRODUCER ROW_HANDLER DEFINES_LOOP_RESULT RAW_NUMBER_RESULT, @ NumericReturnable, @ fields(ResultRegister, Operand, Operand),
    NumericMultiply => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning MultiplicationOperator; js NumericBinary; class NumericMultiply; staged Generic; traits ARITHMETIC_BINARY LEAF_BINARY INLINABLE ACTIVATION_FREE LIFETIME_SAFE DISTANT_PRODUCER ROW_HANDLER DEFINES_LOOP_RESULT RAW_NUMBER_RESULT, @ NumericReturnable, @ fields(ResultRegister, Operand, Operand),
    InitializeThis => CALL_EFFECT.union(Effects::CONTROL).union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; step Body; traits BINDS_THIS NAME_OPERATION BINDING_FORM IMPLICIT_BINDING_UPDATE, @ Register, @ fields(Register, Unused, Unused),
    CacheTemplateObject => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning TemplateSiteIndex; staged Names; step Body; traits TEMPLATE_CACHE_STORE ROW_HANDLER ROW_ONLY, @ Register, @ fields(ResultRegister, Unused, Unused),
    LoadCachedTemplateObject => Effects::READS_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning TemplateSiteIndex; staged Names; step Body; traits TEMPLATE_CACHE_LOAD DISTANT_PRODUCER ROW_HANDLER ROW_ONLY, @ Register, @ fields(ResultRegister, Unused, Unused),
    DefineField => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; js FieldDefinition; class DefineField; staged Names; step Lane; traits FIELD_DEFINE INSTANCE_ELEMENT_DEFINE, @ Register, @ fields(Register, Register, CacheSiteIndex),
    ValidateClassHeritage => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; step Body; traits CLASS_HERITAGE_CHECK, @ Register, @ fields(Register, Unused, Unused),
    SetFieldStrict => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; js FieldStore; staged Property; step Body; traits STRICT_STORE FIELD_STORE NAMED_FIELD_WRITE ROW_ONLY, @ Register, @ fields(Register, Register, CacheSiteIndex),
    SetThisFieldStrict => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; staged Property; step Body; traits THIS_RECEIVER STRICT_STORE FIELD_STORE THIS_FIELD_STORE ROW_ONLY, @ Register, @ fields(Register, Unused, CacheSiteIndex),
    // The general loop's fast arms dispatch on these with the opcodes above, so they share
    // one dense range of opcode numbers.
    LoadLocalPlain => Effects::PURE; layout Scalar; meaning LocalSlot; js PlainLocalLoad; class LoadLocalPlain; staged Local; traits REGISTER_ROW ROW_HANDLER ACTIVATION_FREE FRAME_LOCAL_LOAD PLAIN_LOCAL_LOAD READS_VARIABLE ACCESSES_LOCAL_SLOT, @ Register, @ fields(ResultRegister, NumericLocalTarget, NumericLocalStoreMarker),
    StoreLocalPlain => Effects::PURE; layout Scalar; meaning LocalSlot; js PlainLocalStore; class StoreLocalPlain; staged Local; traits REGISTER_ROW ROW_HANDLER ACTIVATION_FREE FRAME_LOCAL_STORE PLAIN_LOCAL_STORE ACCESSES_LOCAL_SLOT STORES_LOCAL_SLOT, @ Register, @ fields(Register, OptionalRegister, BooleanFlag),
    JumpTrue => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; class JumpTrue; staged Flow; traits REGISTER_ROW LEAF_JUMP INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE JUMPS_ON_TRUE CONDITIONAL_JUMP, @ Register, @ fields(Register, BooleanFlag, Unused),
    // `Call` whose last window argument the instruction before it loaded from the activation's
    // `arguments` binding (`CallPlan::forwards_arguments`).
    CallForwardingArguments => CALL_EFFECT.union(Effects::ALLOCATES); layout CallWindowWithEvalFlags; flow Call; class CallForwardingArguments; staged Call; traits FRAME_RETURNABLE CALL_LINK CALLS_POSITIONAL MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Register),
    WasmI32Add => Effects::PURE; layout Scalar; meaning Unused; class WasmI32AddRegister; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Subtract => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Multiply => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32DivideSigned => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32DivideUnsigned => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32RemainderSigned => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32RemainderUnsigned => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32And => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Or => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Xor => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32ShiftLeft => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32ShiftRightSigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32ShiftRightUnsigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32RotateLeft => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32RotateRight => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Equal => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32NotEqual => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32LessSigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32LessUnsigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32GreaterSigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32GreaterUnsigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32LessEqualSigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32LessEqualUnsigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32GreaterEqualSigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32GreaterEqualUnsigned => Effects::PURE; layout Scalar; meaning Unused; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32AddImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; class WasmI32AddImmediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32SubtractImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; class WasmI32SubtractImmediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32MultiplyImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32DivideSignedImmediate => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32DivideUnsignedImmediate => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32RemainderSignedImmediate => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32RemainderUnsignedImmediate => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32AndImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32OrImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32XorImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32ShiftLeftImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32ShiftRightSignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32ShiftRightUnsignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32RotateLeftImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32RotateRightImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32EqualImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32NotEqualImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32LessSignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32LessUnsignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32GreaterSignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32GreaterUnsignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32LessEqualSignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32LessEqualUnsignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32GreaterEqualSignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32GreaterEqualUnsignedImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    // `(b >>> c) & imm`: a bit-field extraction fused from its two operators.
    WasmI32ShiftRightUnsignedAndImmediate => Effects::PURE; layout Scalar; meaning WasmI32Immediate; class WasmI32ShiftRightUnsignedAnd; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, SignedConstant),
    // `a = b + c`, then jump when `a` is nonzero: a counted loop's step and test.
    WasmI32AddImmediateJumpNonZero => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmI32AddJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(ResultRegister, Register, SignedConstant),
    WasmInstanceBinding => Effects::READS_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning WasmInstanceSlot; class WasmInstanceBinding; staged WasmState; traits WASM_OPCODE ROW_HANDLER WASM_SETUP_ROW, @ Register, @ fields(ResultRegister, Unused, Unused),
    WasmFillRegisters => Effects::PURE; layout Scalar; meaning ConstantIndex; class WasmFillRegisters; staged WasmState; traits WASM_OPCODE ROW_HANDLER REGISTER_FILL WASM_SETUP_ROW, @ Register, @ fields(Unused, RegisterWindowBase, RegisterCount),
    WasmSelect => Effects::PURE; layout RegisterPair; class WasmSelect; staged WasmFloat; traits WASM_OPCODE ROW_HANDLER WASM_SELECT, @ Register, @ fields(ResultRegister, Register, Register),
    WasmJumpI32Zero => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmJumpI32Zero; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Unused, Unused),
    WasmJumpI32NonZero => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmJumpI32NonZero; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Unused, Unused),
    WasmBranchTable => Effects::CONTROL; layout Scalar; meaning BranchTableCases; flow BranchTable; class WasmBranchTable; staged WasmJump; traits ROW_ONLY WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Unused, Unused),
    WasmJumpI32Equal => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32NotEqual => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32LessSigned => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32LessUnsigned => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32GreaterSigned => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32GreaterUnsigned => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32LessEqualSigned => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32LessEqualUnsigned => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32GreaterEqualSigned => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32GreaterEqualUnsigned => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32EqualImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmJumpI32EqualImmediate; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32NotEqualImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmJumpI32NotEqualImmediate; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32LessSignedImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32LessUnsignedImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32GreaterSignedImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32GreaterUnsignedImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32LessEqualSignedImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32LessEqualUnsignedImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32GreaterEqualSignedImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32GreaterEqualUnsignedImmediate => Effects::CONTROL; layout Scalar; meaning JumpTarget; flow ConditionalJump; staged WasmJump; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmI32Unary => Effects::PURE; layout Scalar; meaning WasmI32UnaryOperator; class WasmI32Unary; staged WasmInt; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI64Binary => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmI64BinaryOperator; class WasmI64Binary; staged WasmInt; traits WASM_OPCODE ROW_HANDLER I64_BINARY_FAMILY, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64BinaryImmediate => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmI64BinaryOperator; class WasmI64BinaryImmediate; staged WasmInt; traits WASM_OPCODE ROW_HANDLER I64_BINARY_IMMEDIATE_FAMILY, @ Register, @ fields(ResultRegister, Register, SignedConstant),
    WasmI64Unary => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning WasmI64UnaryOperator; class WasmI64Unary; staged WasmInt; traits WASM_OPCODE ROW_HANDLER I64_UNARY_FAMILY, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI64BinaryRaw => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning WasmI64BinaryOperator; class WasmI64BinaryRaw; staged WasmInt; traits WASM_OPCODE ROW_HANDLER RAW_FORM I64_BINARY_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64BinaryImmediateRaw => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning WasmI64BinaryOperator; class WasmI64BinaryImmediateRaw; staged WasmInt; traits WASM_OPCODE ROW_HANDLER RAW_FORM I64_BINARY_IMMEDIATE_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, SignedConstant),
    WasmI64UnaryRaw => Effects::PURE; layout Scalar; meaning WasmI64UnaryOperator; class WasmI64UnaryRaw; staged WasmInt; traits WASM_OPCODE ROW_HANDLER RAW_FORM I64_UNARY_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmF64BinaryRaw => Effects::PURE; layout Scalar; meaning WasmF64BinaryOperator; class WasmFloatBinary64Raw; staged WasmFloat; traits WASM_OPCODE ROW_HANDLER RAW_FORM F64_BINARY_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF64UnaryRaw => Effects::PURE; layout Scalar; meaning WasmF64UnaryOperator; class WasmFloatUnary64Raw; staged WasmFloat; traits WASM_OPCODE ROW_HANDLER RAW_FORM F64_UNARY_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmReturn64 => Effects::CONTROL; layout Scalar; meaning Unused; flow Terminal; class WasmReturn64; staged Flow; traits WASM_OPCODE RAW_FORM RETURN_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(Register, Unused, Unused),
    WasmScalarConvert => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning WasmScalarConversionOperator; class WasmScalarConvert; staged WasmFloat; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmF32Binary => Effects::PURE; layout Scalar; meaning WasmF32BinaryOperator; class WasmFloatBinary32; staged WasmFloat; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF32Unary => Effects::PURE; layout Scalar; meaning WasmF32UnaryOperator; class WasmFloatUnary32; staged WasmFloat; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmF64Binary => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning WasmF64BinaryOperator; class WasmFloatBinary64; staged WasmFloat; traits WASM_OPCODE ROW_HANDLER F64_BINARY_FAMILY, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF64Unary => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning WasmF64UnaryOperator; class WasmFloatUnary64; staged WasmFloat; traits WASM_OPCODE ROW_HANDLER F64_UNARY_FAMILY, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmTableInit => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; class WasmTableInit; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmIndirectTarget => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmSignatureIndex; class WasmIndirectTarget; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED ROW_HANDLER INDIRECT_TARGET_CHECK, @ Register, @ fields(ResultRegister, Register, Register),
    WasmGlobalGet => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class WasmGlobalGet; staged WasmState; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmGlobalSet => WRITE_THROW.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class WasmGlobalSet; staged WasmState; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Unused),
    WasmRefFunc => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning WasmFunctionIndex; class WasmRefFunc; staged Names; traits WASM_OPCODE ROW_HANDLER REF_FUNC_CHECK, @ Register, @ fields(ResultRegister, Unused, Unused),
    WasmRefIsNull => Effects::PURE; layout Scalar; meaning Unused; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmTableSize => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning Unused; class WasmTableSize; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmTableGet => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning Unused; class WasmTableGet; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED, @ Register, @ fields(ResultRegister, Register, Register),
    WasmTableSet => Effects::WRITES_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning Unused; class WasmTableSet; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmTableGrow => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout RegisterPair; class WasmTableGrow; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED, @ Register, @ fields(ResultRegister, Register, Register),
    WasmTableFill => Effects::WRITES_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; class WasmTableFill; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmTableCopy => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; class WasmTableCopy; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmMemoryInit => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; class WasmMemoryInit; staged Names; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmMemoryCopy => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; class WasmMemoryCopy; staged WasmMemory; traits WASM_OPCODE WASM_MEMORY UNROLL_EXCLUDED ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmMemoryFill => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; class WasmMemoryFill; staged WasmMemory; traits WASM_OPCODE WASM_MEMORY UNROLL_EXCLUDED ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmMemoryAddress => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning ConstantIndex; class WasmMemoryAddress; staged WasmMemory; traits WASM_OPCODE WASM_MEMORY ROW_HANDLER WASM_MEMORY_OFFSET_CONSTANT, @ Register, @ fields(ResultRegister, Register, Register),
    WasmMemoryLoad => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryLoadOperator; class WasmMemoryLoad; staged WasmMemory; traits WASM_OPCODE WASM_MEMORY ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmMemoryStore => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryStoreOperator; class WasmMemoryStore; staged WasmMemory; traits WASM_OPCODE WASM_MEMORY ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI32Load => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; class WasmI32Load; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF32Load => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF64Load => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Load8S => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; class WasmI32Load8S; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Load8U => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; class WasmI32Load8U; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Load16S => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; class WasmI32Load16S; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Load16U => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; class WasmI32Load16U; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load8S => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load8U => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load16S => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load16U => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load32S => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load32U => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Store => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI64Store => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmF32Store => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmF64Store => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI32Store8 => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI32Store16 => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI64Store8 => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI64Store16 => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI64Store32 => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmMemoryOffset; staged WasmMemory; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmMemorySize => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning Unused; class WasmMemorySize; staged WasmMemory; traits WASM_OPCODE WASM_MEMORY ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmMemoryGrow => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning Unused; class WasmMemoryGrow; traits WASM_OPCODE UNROLL_EXCLUDED, @ Register, @ fields(ResultRegister, Register, Register),
    WasmUnreachable => Effects::MAY_THROW.union(Effects::CONTROL).union(Effects::ALLOCATES); layout Scalar; meaning Unused; flow Terminal; class WasmUnreachable; traits WASM_OPCODE, @ Register, @ fields(Unused, Unused, Unused),
    WasmSimd => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning WasmSimdOperator; class WasmSimd; staged WasmVector; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmSimdShuffle => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning ConstantIndex; class WasmSimdShuffle; staged WasmVector; traits WASM_OPCODE ROW_HANDLER WASM_SHUFFLE_CONSTANT, @ Register, @ fields(ResultRegister, Register, Register),
    DefinePropertyRecord => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning PropertyDefinitionMode; class DefinePropertyRecord; staged Names; traits PROPERTY_RECORD_DEFINE, @ Register, @ fields(Register, Register, Register),
    WasmRefAsNonNull => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning WasmNonNullCheck; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI31 => Effects::MAY_THROW.union(Effects::ALLOCATES); layout Scalar; meaning WasmI31Operator; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmRefTest => Effects::READS_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning WasmReferenceTarget; class WasmRefTest; staged Names; traits WASM_OPCODE ROW_HANDLER REFERENCE_TEST_CHECK, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmRefCast => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmReferenceTarget; class WasmRefCast; staged Names; traits WASM_OPCODE ROW_HANDLER REFERENCE_TEST_CHECK, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmRefEq => Effects::PURE; layout Scalar; meaning Unused; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmStructNew => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmStructNewDefault => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Unused, Unused),
    WasmStructGet => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER STRUCT_GET_FAMILY, @ Register, @ fields(ResultRegister, Register, StaticOffset),
    WasmStructGetS => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, StaticOffset),
    WasmStructGetU => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, StaticOffset),
    WasmStructSet => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER STRUCT_SET_FAMILY DEFINES_NOTHING, @ Register, @ fields(Register, Register, StaticOffset),
    WasmStructGetRaw => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER RAW_FORM STRUCT_GET_FAMILY, @ Register, @ fields(ResultRegister, Register, StaticOffset),
    WasmStructSetRaw => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER RAW_FORM STRUCT_SET_FAMILY DEFINES_NOTHING, @ Register, @ fields(Register, Register, StaticOffset),

    WasmArrayNew => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNew; staged Names; traits WASM_OPCODE ROW_HANDLER ARRAY_NEW_CHECK, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArrayNewDefault => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNewDefault; staged Names; traits WASM_OPCODE ROW_HANDLER ARRAY_NEW_CHECK, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmArrayNewFixed => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNewFixed; staged Names; traits WASM_OPCODE ROW_HANDLER ARRAY_NEW_CHECK, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmArrayLen => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),

    WasmArrayGet => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER ARRAY_GET_FAMILY, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArrayGetS => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArrayGetU => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArraySet => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER ARRAY_SET_FAMILY DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmArrayGetRaw => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER RAW_FORM ARRAY_GET_FAMILY, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArraySetRaw => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcField; staged Names; traits WASM_OPCODE ROW_HANDLER RAW_FORM ARRAY_SET_FAMILY DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmExternalConversion => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmExternalConversion; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmArrayFill => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; staged Names; traits WASM_OPCODE ROW_HANDLER DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmArrayCopy => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; staged Names; traits WASM_OPCODE ROW_HANDLER DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmArrayNewData => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNewData; staged Names; traits WASM_OPCODE ROW_HANDLER ARRAY_SEGMENT_CHECK, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmArrayNewElem => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNewElem; staged Names; traits WASM_OPCODE ROW_HANDLER ARRAY_SEGMENT_CHECK, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmArrayInitData => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; staged Names; traits WASM_OPCODE ROW_HANDLER DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmArrayInitElem => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout RegisterPair; staged Names; traits WASM_OPCODE ROW_HANDLER DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),

    WasmExceptionNew => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; traits WASM_OPCODE WASM_EXCEPTION_WINDOW, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmExceptionMatch => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; traits WASM_OPCODE, @ Register, @ fields(ResultRegister, Register, Register),
    WasmExceptionPayload => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmExceptionFieldIndex; staged Names; traits WASM_OPCODE, @ Register, @ fields(ResultRegister, Register, WasmPayloadType),
    WasmThrowRef => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::CONTROL).union(Effects::ALLOCATES); layout Scalar; meaning Unused; flow Terminal; staged Names; traits WASM_OPCODE DEFINES_NOTHING, @ Register, @ fields(Register, Unused, Unused),
    WasmStructNewDesc => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmStructNewDefaultDesc => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; staged Names; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmRefGetDesc => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmGcTypeIndex; class WasmRefGetDesc; staged Names; traits WASM_OPCODE ROW_HANDLER REF_GET_DESC_CHECK, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmDescriptorTest => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmReferenceTarget; class WasmDescriptorTest; staged Names; traits WASM_OPCODE ROW_HANDLER DESCRIPTOR_REFERENCE_CHECK, @ Register, @ fields(ResultRegister, Register, Register),
    WasmDescriptorCast => Effects::READS_HEAP.union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmReferenceTarget; class WasmDescriptorCast; staged Names; traits WASM_OPCODE ROW_HANDLER DESCRIPTOR_REFERENCE_CHECK, @ Register, @ fields(ResultRegister, Register, Register),

    WasmAtomicAccess => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::MAY_THROW).union(Effects::ALLOCATES); layout Scalar; meaning WasmAtomicOperator; staged Names; traits WASM_OPCODE WASM_ATOMIC_WINDOW, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmAtomicFence => Effects::READS_HEAP.union(Effects::WRITES_HEAP).union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Names; traits WASM_OPCODE DEFINES_NOTHING, @ Register, @ fields(Unused, Unused, Unused),
    SetFunctionDebugName => Effects::WRITES_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning AtomIndex; staged Names; step Lane, @ Register, @ fields(Register, Unused, Unused),
    // `arguments.length` and `arguments[key]` of the `arguments` binding in the local slot:
    // an unmaterialized binding answers from the values its activation kept
    // (`Function::kept_arguments`); any other value is read as `GetField` and
    // `GetIndex` read it.
    ArgumentsLength => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning LocalSlot; class ArgumentsLength; staged Names; step LaneResult; traits ARGUMENTS_READ FRAME_SLOT_READ DISTANT_PRODUCER ROW_HANDLER ARGUMENTS_LENGTH_READ, @ Register, @ fields(ResultRegister, Unused, Unused),
    ArgumentGet => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning LocalSlot; class ArgumentGet; staged Names; step LaneResult; traits ARGUMENTS_READ FRAME_SLOT_READ DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    // `rest.length` and `rest[key]` of a rest parameter read nowhere else (`Function::rest_view`):
    // the values its activation kept past its first `imm` parameters, with no array made.
    // A key other than an index those values hold makes the rest array and reads it.
    // The rest register (`b` of `RestLength`, `c` of `RestGet`) holds `undefined` where the
    // entry kept the values, else the array an entry made, which they then read.
    RestLength => Effects::READS_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning ArrayLength; class RestLength; staged Names; step Lane; traits ROW_HANDLER REST_LENGTH_READ REST_VALUES_READ, @ Register, @ fields(ResultRegister, Register, Unused),
    RestGet => READ_THROW.union(Effects::ALLOCATES); layout Scalar; meaning ArrayLength; class RestGet; staged Names; step Lane; traits BOXED_RESULT ROW_HANDLER REST_INDEX_READ REST_VALUES_READ, @ Register, @ fields(ResultRegister, Register, Register),
    // `CallSpread` of a rest parameter `compile::rest_reads` keeps as a view: its window holds
    // the rest register, `undefined` where the entry kept the values passed, which it spreads.
    CallRest => CALL_EFFECT.union(Effects::ALLOCATES); layout SingleArgumentCallWindowWithEvalFlags; flow Call; class CallRest; staged Names; traits CALL_LINK REST_SPREAD_CALL REST_VALUES_READ, @ Returnable, @ fields(ResultRegister, Register, Register),
    // A first-call stub's body: calls its chunk with its arguments and `new.target` (`Vm::call_first_chunk`).
    CallFirstChunk => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning Unused; staged Call; traits FIRST_CALL_CHUNK, @ Register, @ fields(ResultRegister, Register, Register),
    // `a` = whether `b`, a base class constructor's fresh receiver, already holds the run of
    // leading constant fields (`ConstantField`) whose defines follow the `JumpTrue` of `a` that
    // skips them: its exact shape is the one the run's first `DefineField` (cache site `c`) found
    // already holding its name, as only a receiver made in the run's layout does
    // (`vm::preshaped_receiver`, `Vm::constant_fields_held`). It reads one cache entry and a
    // shape, and raises nothing; not taking the skip is always exact too, as the defines then
    // write each value over itself (`compile::class::emit_instance_fields`).
    ConstantFieldsHeld => Effects::READS_HEAP; layout Scalar; meaning Unused; staged Names; step LaneResult; traits ROW_HANDLER HELD_FIELDS_TEST, @ Register, @ fields(ResultRegister, Register, CacheSiteIndex),
    WasmSegmentDrop => Effects::WRITES_HEAP.union(Effects::ALLOCATES); layout Scalar; meaning WasmInstanceSlot; class WasmSegmentDrop; traits WASM_OPCODE, @ Register, @ fields(Unused, Unused, Unused),
    // Synthetic records only (`LANE_RECORD`): the lane view's prologue records, which no bytecode holds. A frameless activation
    // of a function the JavaScript tier may claim starts at `TierPrologue` (`imm` the function, `a` its parameter
    // count); a specialized body's prologue is `BodyEntry` (`imm` the function, `b` whether it binds `this`).
    // Their staged rows are `Operation::Prologue` and `Operation::BodyEntry` (`staged::prologue`).
    TierPrologue => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class TierPrologue; staged Lane; traits LANE_RECORD, @ Register, @ fields(Unused, Unused, Unused),
    BodyEntry => CALL_EFFECT.union(Effects::ALLOCATES); layout Scalar; meaning Unused; class BodyEntry; staged Lane; traits LANE_RECORD, @ Register, @ fields(Unused, Unused, Unused),
    // A counted numeric `for` loop (`staged::counted_loop`): `CountedLoopPrep` (`a` the window base, `imm` the skip target)
    // prepares the window `a..a+5` (ctrl, lim, step, rem, mode) and jumps past the loop where it runs no iteration;
    // `CountedLoopStep` (`a` the visible control register, `b` the window base, `imm` the loop head) advances the
    // counter at the end of the body and jumps back to the head where the loop continues. Both leave at the VM's
    // exact path where a window operand is no Number or the step is zero. `CountedLoopPrep`'s C flag marks a loop whose
    // bounds the front end proved small integers (`static_range`): its prepare skips the operand check.
    CountedLoopPrep => READ_THROW.union(Effects::CONTROL); layout Scalar; meaning JumpTarget; flow ConditionalJump; class CountedLoop; staged CountedLoop; step Body; traits ACTIVATION_FREE FRAME_ONLY LIFETIME_SAFE ROW_ONLY CONDITIONAL_JUMP READS_VALUES, @ Register, @ fields(LoopWindowBase, Unused, BooleanFlag),
    CountedLoopStep => READ_THROW.union(Effects::CONTROL); layout Scalar; meaning JumpTarget; flow ConditionalJump; class CountedLoop; staged CountedLoop; step Body; traits ACTIVATION_FREE FRAME_ONLY LIFETIME_SAFE ROW_ONLY CONDITIONAL_JUMP READS_VALUES, @ Register, @ fields(WriteRegister, LoopWindowBase, Unused),
);

const _: () = {
    let mut index = 0;
    while index < Op::COUNT {
        let fields = Op::OPERAND_LAYOUTS[index];
        let immediate_role = Op::IMMEDIATE_ROLES[index];
        let immediate_layout = Op::IMMEDIATE_LAYOUTS[index];
        assert!(!matches!(
            (immediate_role, immediate_layout),
            (ImmediateRole::LayoutEncoded, ImmediateLayout::Scalar)
        ));
        assert!(
            matches!(Op::RESULT_LAYOUTS[index], ResultLayout::Register)
                || matches!(fields.a, FieldLayout::ResultRegister)
        );
        if matches!(fields.a, FieldLayout::NumericLocalStoreMarker)
            || matches!(fields.b, FieldLayout::NumericLocalStoreMarker)
            || matches!(fields.c, FieldLayout::NumericLocalStoreMarker)
        {
            assert!(matches!(
                (fields.b, fields.c),
                (
                    FieldLayout::NumericLocalTarget,
                    FieldLayout::NumericLocalStoreMarker
                )
            ));
        }
        if matches!(fields.a, FieldLayout::ConstructArguments)
            || matches!(fields.b, FieldLayout::ConstructArguments)
            || matches!(fields.c, FieldLayout::ConstructArguments)
        {
            assert!(matches!(
                (fields.c, immediate_layout),
                (
                    FieldLayout::ConstructArguments,
                    ImmediateLayout::ConstructCountAndFlags
                )
            ));
        }
        if matches!(fields.a, FieldLayout::FieldLookupCacheSiteIndex)
            || matches!(fields.b, FieldLayout::FieldLookupCacheSiteIndex)
            || matches!(fields.c, FieldLayout::FieldLookupCacheSiteIndex)
        {
            assert!(matches!(
                (fields.b, fields.c, immediate_role),
                (
                    FieldLayout::FieldBase,
                    FieldLayout::FieldLookupCacheSiteIndex,
                    ImmediateRole::FieldLookup
                )
            ));
        }
        if matches!(fields.a, FieldLayout::WideIndexChunk)
            || matches!(fields.b, FieldLayout::WideIndexChunk)
            || matches!(fields.c, FieldLayout::WideIndexChunk)
        {
            assert!(matches!(
                (fields.a, fields.b, fields.c, immediate_role),
                (
                    FieldLayout::WideIndexChunk,
                    FieldLayout::WideIndexChunk,
                    FieldLayout::WideIndexChunk,
                    ImmediateRole::WideInstructionIndex
                )
            ));
        }
        index += 1;
    }
};
