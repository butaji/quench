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
    OBJECT_PAIR => MakeObject2,
    OBJECT_LITERAL_ROW => MakeObjectLiteral,
    SUPER_CONST_ARRAY_OBJECT => SuperConstArrayObject2,
    TIER_PROLOGUE => TierPrologue,
    BODY_ENTRY => BodyEntry,
}


opcodes!($;
    Nop; layout Scalar; meaning Unused; js Noop; class Nop; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits LEAF_VALUE SCALAR_REGION FRAME_ONLY NO_OP NO_STEP, @ Register, @ fields(Unused, Unused, Unused),
    CloneEnv; layout Scalar; meaning EnvironmentCloneIndex; class CloneEnv; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits NAME_OPERATION ENVIRONMENT_CLONE ENVIRONMENT_CAPTURE ROW_HANDLER, @ Register, @ fields(Unused, Unused, Unused),
    Wide; layout Scalar; meaning WideInstructionIndex; class Other; staged None; spread_route Other; method_receiver Other; allocation_route Other; traits NO_STEP, @ Register, @ fields(WideIndexChunk, WideIndexChunk, WideIndexChunk),
    LoadConst; layout Scalar; meaning ConstantIndex; js LoadConst; class LoadConst; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits WASM_LOWERED LEAF_VALUE INLINABLE ACTIVATION_FREE SCALAR_REGION LIFETIME_SAFE REMOVABLE_WHEN_DEAD CONSTANT_LOAD DEFINES_LOOP_RESULT, @ Register, @ fields(ResultRegister, Unused, Unused),
    LoadLocal; layout Scalar; meaning LocalSlot; class LoadLocal; staged Local; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned LoadLocal; traits WASM_LOWERED ROW_HANDLER ACTIVATION_FREE FRAME_LOCAL_LOAD RELOCATABLE_LOCAL LOCAL_BINDING_LOAD FRAME_SLOT_READ CHECKED_LOCAL ACCESSES_LOCAL_SLOT LOCAL_SLOT_LOAD, @ Register, @ fields(ResultRegister, NumericLocalTarget, NumericLocalStoreMarker),
    StoreLocal; layout Scalar; meaning LocalSlot; class StoreLocal; staged Local; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned StoreLocal; traits WASM_LOWERED ROW_HANDLER ACTIVATION_FREE FRAME_LOCAL_STORE LOCAL_BINDING_STORE RELOCATABLE_LOCAL LOCAL_SLOT_STORE CHECKED_LOCAL LANE_WRITES_RESULT ACCESSES_LOCAL_SLOT STORES_LOCAL_SLOT, @ Register, @ fields(Register, OptionalRegister, BooleanFlag),
    StoreVarBinding; layout Scalar; meaning LocalSlot; class StoreVarBinding; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits NAME_OPERATION BINDING_FORM IMPLICIT_BINDING_UPDATE STORES_VAR_BINDING, @ Register, @ fields(Register, Unused, Unused),
    LoadEnvLocal; layout Scalar; meaning LocalSlot; class LoadEnvLocal; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned LoadLocal; traits ENV_LOCAL_LOAD ENV_LOCAL_ACCESS ROW_HANDLER BOXED_RESULT ACCESSES_LOCAL_SLOT DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE CAPTURES_FRAME_SLOTS LOCAL_SLOT_LOAD, @ Register, @ fields(ResultRegister, Unused, Unused),
    StoreEnvLocal; layout Scalar; meaning LocalSlot; class StoreEnvLocal; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned StoreEnvLocal; traits ENV_LOCAL_STORE ENV_LOCAL_ACCESS LOCAL_SLOT_STORE ROW_HANDLER ACCESSES_LOCAL_SLOT STORES_LOCAL_SLOT CAPTURES_FRAME_SLOTS, @ Register, @ fields(Register, OptionalRegister, BooleanFlag),
    LoadCapture; layout CaptureDepthAndSlot; js CapturedValue; class LoadCapture; staged Value; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned LoadCapture; traits ROW_HANDLER BOXED_RESULT INLINABLE CAPTURE_LOAD CAPTURE_ACCESS READS_VARIABLE DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE, @ Register, @ fields(ResultRegister, Unused, Unused),
    StoreCapture; layout CaptureDepthAndSlot; class StoreCapture; staged Value; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned StoreCapture; traits ROW_HANDLER CAPTURE_STORE CAPTURE_ACCESS LOWERS_IN_LOOP, @ Register, @ fields(Register, Unused, Unused),
    LoadName; layout Scalar; meaning AtomIndex; class LoadName; staged Proved; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned LoadName; traits BOXED_RESULT UNIT_REWRITTEN NAME_LEAF NAME_OPERATION GLOBAL_NAME_ACCESS NAME_LOAD BY_NAME_ACCESS ROW_HANDLER DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE, @ Register, @ fields(ResultRegister, Unused, CacheSiteIndex),
    LoadNameCall; layout Scalar; meaning AtomIndex; class LoadNameCall; staged Proved; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned LoadNameCall; traits NAME_OPERATION CALL_LINK GLOBAL_NAME_ACCESS NAME_LOAD BY_NAME_ACCESS ROW_HANDLER NAME_LOAD_CALL, @ Register, @ fields(ResultRegister, WriteRegister, CacheSiteIndex),
    LoadNameTypeof; layout Scalar; meaning AtomIndex; class LoadNameTypeof; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned LoadNameTypeof; traits NAME_OPERATION GLOBAL_NAME_ACCESS NAME_LOAD BY_NAME_ACCESS DISTANT_PRODUCER ROW_HANDLER NAME_LOAD_TYPEOF, @ Register, @ fields(ResultRegister, Unused, CacheSiteIndex),
    ResolveName; layout Scalar; meaning AtomIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits NAME_OPERATION BINDING_FORM BY_NAME_ACCESS ROW_HANDLER NAME_RESOLVE SCOPE_BINDING_READ, @ Register, @ fields(ResultRegister, BooleanFlag, CacheSiteIndex),
    LoadResolvedName; layout Scalar; meaning AtomIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits NAME_OPERATION BINDING_FORM SCOPE_BINDING_READ, @ Register, @ fields(ResultRegister, Register, BooleanFlag),
    DeleteName; layout Scalar; meaning AtomIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits NAME_OPERATION BINDING_FORM BY_NAME_ACCESS IMPLICIT_BINDING_UPDATE, @ Register, @ fields(ResultRegister, Unused, Unused),
    StoreName; layout Scalar; meaning AtomIndex; class StoreName; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned StoreName; traits NAME_OPERATION GLOBAL_NAME_ACCESS NAME_STORE BY_NAME_ACCESS ROW_HANDLER LANE_WRITES_RESULT, @ Register, @ fields(Register, BooleanFlag, CacheSiteIndex),
    // `imm` is the declaration index of a script-top-level lexical (`global_declarations.lexical`); each
    // falls back to the by-name operation of its atom when the binding is not yet initialized.
    LoadGlobalLexical; layout Scalar; meaning GlobalLexicalIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits ROW_HANDLER BOXED_RESULT UNIT_REWRITTEN, @ Register, @ fields(ResultRegister, Unused, CacheSiteIndex),
    StoreGlobalLexical; layout Scalar; meaning GlobalLexicalIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits ROW_HANDLER, @ Register, @ fields(Register, BooleanFlag, CacheSiteIndex),
    StoreResolvedName; layout Scalar; meaning AtomIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits NAME_OPERATION BINDING_FORM ROW_HANDLER IMPLICIT_BINDING_UPDATE, @ Register, @ fields(Register, Register, BooleanFlag),
    LoadThis; layout Scalar; meaning Unused; class LoadThis; staged Value; spread_route Other; method_receiver Other; allocation_route Other; traits UNIT_REWRITTEN THIS_LEAF ROW_HANDLER BOXED_RESULT LOWERS_IN_LOOP CARRIES_BOXED_VALUE, @ Register, @ fields(ResultRegister, Unused, Unused),
    LoadCallee; layout Scalar; meaning Unused; class LoadCallee; staged Value; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, Unused, Unused),
    LoadImportMeta; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body, @ Register, @ fields(ResultRegister, Unused, Unused),
    MakeClosure; layout Scalar; meaning ClosureFunctionIndex; class MakeClosure; staged Literal; spread_route Other; method_receiver Other; allocation_route Closure; step Body; traits MAKES_CLOSURE ENVIRONMENT_CAPTURE ROW_HANDLER CAPTURES_FRAME_SLOTS, @ Register, @ fields(ResultRegister, Unused, Unused),
    MakeArray; layout Scalar; meaning ArrayLength; class MakeArray; staged Literal; spread_route Other; method_receiver Other; allocation_route Array; step Body; traits WASM_LOWERED ARRAY_MAKE DISTANT_PRODUCER ROW_HANDLER ALLOCATES, @ Register, @ fields(ResultRegister, BooleanFlag, BooleanFlag),
    MakeConstArray; layout Scalar; meaning ConstantIndex; class MakeConstArray; staged Literal; spread_route Other; method_receiver Other; allocation_route ConstArray; step Body; traits CONST_ARRAY_OBJECT2_HEAD DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, ElementCount, Unused),
    // `a` = the position among the `b` string constants from `imm` of the first strictly equal
    // to register `c`, or `b` when none is: a string `switch`'s case selector, which a
    // `WasmBranchTable` follows.
    StringCaseIndex; layout Scalar; meaning ConstantIndex; class StringCaseIndex; staged Lane; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits ROW_HANDLER ROW_ONLY, @ Register, @ fields(ResultRegister, ElementCount, Register),
    // `a` = the slot among the `b` dense int labels from `imm` the discriminant `c` names, when it is an
    // integral double in the run, else `b`: an int `switch`'s jump table index.
    IntCaseIndex; layout Scalar; meaning IntCaseMinimum; class Other; staged Generic; spread_route Other; method_receiver Other; allocation_route Other; traits ROW_HANDLER, @ Register, @ fields(ResultRegister, ElementCount, Register),
    MakeLiteralTemplate; layout Scalar; meaning LiteralTemplateIndex; class Other; staged Literal; spread_route Other; method_receiver Other; allocation_route Template; step Body; traits DISTANT_PRODUCER, @ Register, @ fields(ResultRegister, Unused, Unused),
    MakeObject; layout Scalar; meaning Unused; js ObjectAllocation; class MakeObject; staged Literal; spread_route Other; method_receiver Other; allocation_route Empty; step Body; traits OBJECT_MAKE DISTANT_PRODUCER ROW_HANDLER ALLOCATES, @ Register, @ fields(ResultRegister, Unused, Unused),
    MakeObject2; layout Scalar; meaning ObjectSiteIndex; class MakeObject2; staged Literal; spread_route Other; method_receiver Other; allocation_route ObjectPair; step Body; traits RETURNING_OBJECT FRAME_RETURNABLE CONST_ARRAY_OBJECT2_TAIL PAIR_LITERAL_MAKE ROW_HANDLER ALLOCATES, @ Returnable, @ fields(ResultRegister, Register, Register),
    MakeObjectLiteral; layout Scalar; meaning ObjectSiteIndex; class MakeObjectLiteral; staged Literal; spread_route Other; method_receiver Other; allocation_route ObjectLiteral; step Body; traits RETURNING_OBJECT_LITERAL FRAME_RETURNABLE WINDOW_LITERAL_MAKE DISTANT_PRODUCER ROW_HANDLER ALLOCATES, @ Returnable, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    SuperConstArrayObject2; layout Scalar; meaning SuperinstructionIndex; class SuperConstArrayObject2; staged Literal; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits RETURNING_LITERAL FRAME_RETURNABLE FUSED_CONST_ARRAY_OBJECT2 ROW_HANDLER, @ Returnable, @ fields(ResultRegister, Unused, Unused),
    GetIterator; layout Scalar; meaning Unused; class GetIterator; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    GetAsyncIterator; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits ROW_HANDLER ROW_ONLY, @ Register, @ fields(ResultRegister, Register, Unused),
    CreateRegExpLiteral; layout Scalar; meaning RegExpLiteralSiteIndex; class CreateRegExpLiteral; staged Literal; spread_route Other; method_receiver Other; allocation_route RegExp; step Body; traits DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, OptionalReadRegister, Unused),
    IteratorClose; layout Scalar; meaning Unused; class IteratorClose; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    // ArrayAccumulation past a literal's static prefix: `length` elisions, then the optional
    // value (iterated when the flag marks a spread), appended at the array's length.
    AppendArray; layout Scalar; meaning ArrayLength; class AppendArray; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits ROW_HANDLER ARRAY_APPEND, @ Register, @ fields(Register, OptionalReadRegister, BooleanFlag),
    RequireObjectCoercible; layout Scalar; meaning Unused; class RequireObjectCoercible; staged Value; spread_route Other; method_receiver Other; allocation_route Other; traits ROW_HANDLER INLINABLE LIFETIME_SAFE INDEXED_RECEIVER LOWERS_IN_LOOP, @ Register, @ fields(Unused, Register, Unused),
    RequireIteratorResult; layout Scalar; meaning Unused; class RequireIteratorResult; staged Value; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits ROW_HANDLER, @ Register, @ fields(BooleanFlag, Register, Unused),
    // Reads the frame's `this` binding and continues or throws: a lane step in place
    // (`lane_general_step`) where the lane runs the derived constructor's frame.
    SuperCallCheck; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits NAME_OPERATION CALL_LINK BINDING_FORM SUPER_CALL_CHECK IMPLICIT_BINDING_UPDATE, @ Register, @ fields(Unused, Unused, Unused),
    IteratorCleanupPush; layout Scalar; meaning Unused; class IteratorCleanupPush; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits ROW_HANDLER ROW_ONLY LANE_WRITES_RESULT, @ Register, @ fields(Register, Register, Unused),
    IteratorCleanupPop; layout Scalar; meaning Unused; class IteratorCleanupPop; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits ROW_HANDLER ROW_ONLY LANE_WRITES_RESULT, @ Register, @ fields(Unused, Unused, Unused),
    // `a` = the next key of the for-in state `b` (`Vm::for_in_next`) that is still an enumerable property; to `imm` once none is left.
    ForInNext; layout Scalar; meaning JumpTarget; flow ConditionalJump; class ForInNext; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits LANE_LOOP_EXIT ROW_ONLY, @ Register, @ fields(ResultRegister, Register, Unused),
    // `a` = the for-in state over `b` (`Vm::for_in_start`): its key snapshot, at the first key.
    ForInStart; layout Scalar; meaning Unused; class ForInStart; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    GetEnumerated; layout RegisterPair; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits BOXED_RESULT ROW_HANDLER LANE_WRITES_RESULT, @ Register, @ fields(ResultRegister, Register, Register),
    SetFunctionName; layout Scalar; meaning AtomIndex; class SetFunctionName; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits ROW_HANDLER, @ Register, @ fields(Register, Unused, CacheSiteIndex),
    SetFunctionNameKey; layout Scalar; meaning FunctionNamePrefix; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits FUNCTION_NAME_KEY_SET ROW_HANDLER, @ Register, @ fields(Register, Register, Unused),
    InitializeTdz; layout Scalar; meaning LocalSlot; class InitializeTdz; staged Local; spread_route Other; method_receiver Other; allocation_route Other; step Body; owned InitializeTdz; traits TDZ_INITIALIZE ROW_HANDLER CHECKED_LOCAL LANE_WRITES_RESULT ACCESSES_LOCAL_SLOT, @ Register, @ fields(Unused, Unused, Unused),
    Await; layout Scalar; meaning Unused; class Await; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits SUSPENDS SUSPENSION_POINT, @ Register, @ fields(ResultRegister, Register, Unused),
    Yield; layout Scalar; meaning Unused; class Yield; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits SUSPENDS SUSPENSION_POINT, @ Register, @ fields(ResultRegister, Register, Unused),
    YieldStar; layout RegisterPair; class YieldStar; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits SUSPENSION_POINT SUSPENDS DEFINES_REGISTER_PAIR, @ RegisterReadWrite, @ fields(ResultRegister, Register, ReadWriteRegister),
    GetField; layout Scalar; meaning FieldLookup; js GetField; class GetField; staged Property; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits BOXED_RESULT FIELD_LEAF RETURNING_FIELD INLINABLE FRAME_RETURNABLE ROW_ONLY DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE, @ ReturnableAndThis, @ fields(ResultRegister, FieldBase, FieldLookupCacheSiteIndex),
    GetIndex; layout Scalar; meaning Unused; class GetIndex; staged Element; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits WASM_LOWERED BOXED_RESULT INLINABLE ELEMENT_ACCESS LIFETIME_SAFE ELEMENT_LOAD INDEXED_RECEIVER DISTANT_PRODUCER ROW_ONLY LANE_WRITES_RESULT DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE READS_VALUES, @ Register, @ fields(ResultRegister, NumericIndexOperand, NumericIndexOperand),
    ToPropertyKey; layout Scalar; meaning Unused; class ToPropertyKey; staged Generic; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits PROPERTY_KEY_CONVERT DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    ToNumeric; layout Scalar; meaning Unused; class ToNumeric; staged Value; spread_route Other; method_receiver Other; allocation_route Other; traits ROW_HANDLER INLINABLE LIFETIME_SAFE DISTANT_PRODUCER ROW_ONLY DEFINES_LOOP_RESULT READS_VALUES, @ Register, @ fields(ResultRegister, Register, Unused),
    CopyDataProperties; layout Scalar; meaning Unused; class CopyDataProperties; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane, @ Register, @ fields(Register, Register, Register),
    MarkPrivateName; layout Scalar; meaning AtomIndex; class MarkPrivateName; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits PRIVATE_NAME_MARK INSTANCE_ELEMENT_DEFINE, @ Register, @ fields(Unused, Register, Register),
    DefinePrivateField; layout Scalar; meaning AtomIndex; class DefinePrivateField; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits PRIVATE_FIELD_DEFINE INSTANCE_ELEMENT_DEFINE, @ Register, @ fields(Register, Register, Register),
    SetField; layout Scalar; meaning AtomIndex; js FieldStore; class Other; staged Property; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits INLINABLE SLOPPY_STORE OBJECT_FIELD_STORE NAMED_FIELD_WRITE ROW_ONLY, @ Register, @ fields(Register, Register, CacheSiteIndex),
    DefineComputedField; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits COMPUTED_FIELD_DEFINE INSTANCE_ELEMENT_DEFINE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    SetThisField; layout Scalar; meaning AtomIndex; class Other; staged Property; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits THIS_RECEIVER INLINABLE THIS_FIELD_SINK SLOPPY_STORE THIS_FIELD_STORE ROW_ONLY, @ Register, @ fields(Register, Unused, CacheSiteIndex),
    SetIndex; layout Scalar; meaning BooleanFlag; class SetIndex; staged Element; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits INLINABLE ELEMENT_ACCESS LIFETIME_SAFE ELEMENT_STORE INDEXED_RECEIVER ROW_ONLY LOWERS_IN_LOOP READS_VALUES, @ Register, @ fields(Register, Register, Register),
    DefineArrayElement; layout Scalar; meaning ArrayIndex; class DefineArrayElement; staged Literal; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits WASM_LOWERED ROW_HANDLER LANE_WRITES_RESULT LOWERS_IN_LOOP, @ Register, @ fields(Register, Register, Unused),
    Binary; layout Scalar; meaning BinaryOperator; js NumericBinary; class Binary; staged Generic; spread_route Other; method_receiver Other; allocation_route Other; step Body; value Binary; traits ARITHMETIC_BINARY BINARY_RESULT LEAF_BINARY RETURNING_BINARY INLINABLE ACTIVATION_FREE LIFETIME_SAFE CONST_ARRAY_OBJECT2_OPERAND DISTANT_PRODUCER ROW_HANDLER DEFINES_LOOP_RESULT RAW_NUMBER_RESULT, @ NumericReturnable, @ fields(ResultRegister, Operand, Operand),
    IncDec; layout Scalar; meaning BooleanFlag; class IncDec; staged Value; spread_route Other; method_receiver Other; allocation_route Other; traits ROW_HANDLER LEAF_VALUE INLINABLE SCALAR_REGION LIFETIME_SAFE INCREMENT_UPDATE ROW_ONLY DEFINES_LOOP_RESULT READS_VALUES, @ Register, @ fields(ResultRegister, Register, Unused),
    Unary; layout Scalar; meaning UnaryOperator; js NumericUnary; class Unary; staged Value; spread_route Other; method_receiver Other; allocation_route Other; step Body; value Unary; traits LEAF_VALUE RETURNING_UNARY INLINABLE ACTIVATION_FREE FRAME_RETURNABLE LIFETIME_SAFE ROW_ONLY ROW_HANDLER DEFINES_LOOP_RESULT READS_VALUES RAW_NUMBER_RESULT, @ Returnable, @ fields(ResultRegister, Register, BooleanFlag),
    // `a` = ToString of each register of the window `b` of `c` registers, concatenated in
    // order: a template literal's string (ECMA-262 13.15.5.1), made at once.
    StringConcat; layout Scalar; meaning Unused; js StringConcatenation; class Other; staged Literal; spread_route Other; method_receiver Other; allocation_route Concat; step Body; traits STRING_CONCAT INLINABLE DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    Delete; layout Scalar; meaning BooleanFlag; class Delete; staged Property; spread_route Other; method_receiver Other; allocation_route Other; step Body, @ Register, @ fields(ResultRegister, Register, Register),
    CheckPrivate; layout Scalar; meaning AtomIndex; class CheckPrivate; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits PRIVATE_BRAND_CHECK, @ Register, @ fields(Register, Unused, Unused),
    PrivateIn; layout Scalar; meaning AtomIndex; class PrivateIn; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits DISTANT_PRODUCER, @ Register, @ fields(ResultRegister, Register, Unused),
    Move; layout Scalar; meaning Unused; js Move; class Move; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_LOWERED LEAF_VALUE INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE REGISTER_COPY REMOVABLE_WHEN_DEAD REGISTER_ROW DEFINES_LOOP_RESULT CARRIES_BOXED_VALUE READS_VALUES, @ Register, @ fields(ResultRegister, Register, Unused),
    Call; layout CallWindowWithEvalFlags; flow Call; class Call; staged Call; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_LOWERED UNIT_REWRITTEN INLINABLE FRAME_RETURNABLE CALL_LINK PLAIN_CALL CALL_INVOKE ORDINARY_CALL CALLS_POSITIONAL MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Register),
    CallArray; layout SingleArgumentCallWindowWithEvalFlags; flow Call; class CallArray; staged Names; spread_route Array; method_receiver Other; allocation_route Other; traits CALL_LINK ORDINARY_CALL MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Register),
    CallSpread; layout SingleArgumentCallWindowWithEvalFlags; flow Call; class CallSpread; staged Names; spread_route Iterable; method_receiver Other; allocation_route Other; traits CALL_LINK SPREAD_CALL MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Register),
    CallKnown; layout CallWindow; flow Call; class Other; staged Call; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_LOWERED CALL_LINK, @ Returnable, @ fields(ResultRegister, FunctionIndex, Unused),
    CallMethod; layout Scalar; meaning MethodSiteIndex; flow Call; class CallMethod; staged Call; spread_route Other; method_receiver Register; allocation_route Other; traits CALL_LINK MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Unused),
    CallThisMethod; layout Scalar; meaning MethodSiteIndex; flow Call; class Other; staged Call; spread_route Other; method_receiver This; allocation_route Other; traits THIS_RECEIVER CALL_LINK, @ Returnable, @ fields(ResultRegister, Unused, Unused),
    Construct; layout ConstructCountAndFlags; flow Call; class Construct; staged Call; spread_route SuperConstruct; method_receiver Other; allocation_route Other; traits UNIT_REWRITTEN INLINABLE FRAME_RETURNABLE CALL_LINK CONSTRUCTION ALLOCATES, @ Returnable, @ fields(ResultRegister, Register, ConstructArguments),
    Jump; layout Scalar; meaning JumpTarget; flow Jump; js Jump; class Jump; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_LOWERED LEAF_JUMP INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE UNCONDITIONAL_JUMP REGISTER_ROW LOWERS_IN_LOOP, @ Register, @ fields(Unused, Unused, Unused),
    JumpFalse; layout Scalar; meaning JumpTarget; flow ConditionalJump; class JumpFalse; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits LEAF_JUMP INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE JUMPS_ON_FALSE REGISTER_ROW CONDITIONAL_JUMP, @ Register, @ fields(Register, BooleanFlag, Unused),
    JumpBinaryFalse; layout Scalar; meaning JumpTarget; flow ConditionalJump; class JumpBinaryFalse; staged Generic; spread_route Other; method_receiver Other; allocation_route Other; step Body; value CompareJump; traits LEAF_BINARY INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE FUSED_BINARY_JUMP ROW_ONLY CONDITIONAL_JUMP READS_VALUES, @ Register, @ fields(BinaryOperator, Operand, Operand),
    Return; layout Scalar; meaning Unused; flow Terminal; js Return; class Return; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_LOWERED UNIT_REWRITTEN LEAF_VALUE INLINABLE ACTIVATION_FREE SCALAR_REGION RETURN_VALUE RETURN_FAMILY ROW_ONLY LOWERS_IN_LOOP, @ Register, @ fields(Register, BooleanFlag, Unused),
    Throw; layout Scalar; meaning Unused; flow Terminal; class Throw; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits UNIT_REWRITTEN INLINABLE RAISES ROW_ONLY, @ Register, @ fields(Register, Unused, Unused),
    NumericAdd; layout Scalar; meaning AdditionOperator; js NumericBinary; class NumericAdd; staged Generic; spread_route Other; method_receiver Other; allocation_route Other; traits ARITHMETIC_BINARY LEAF_BINARY INLINABLE ACTIVATION_FREE LIFETIME_SAFE DISTANT_PRODUCER ROW_HANDLER DEFINES_LOOP_RESULT RAW_NUMBER_RESULT, @ NumericReturnable, @ fields(ResultRegister, Operand, Operand),
    NumericMultiply; layout Scalar; meaning MultiplicationOperator; js NumericBinary; class NumericMultiply; staged Generic; spread_route Other; method_receiver Other; allocation_route Other; traits ARITHMETIC_BINARY LEAF_BINARY INLINABLE ACTIVATION_FREE LIFETIME_SAFE DISTANT_PRODUCER ROW_HANDLER DEFINES_LOOP_RESULT RAW_NUMBER_RESULT, @ NumericReturnable, @ fields(ResultRegister, Operand, Operand),
    InitializeThis; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits BINDS_THIS NAME_OPERATION BINDING_FORM IMPLICIT_BINDING_UPDATE, @ Register, @ fields(Register, Unused, Unused),
    CacheTemplateObject; layout Scalar; meaning TemplateSiteIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits TEMPLATE_CACHE_STORE ROW_HANDLER ROW_ONLY, @ Register, @ fields(ResultRegister, Unused, Unused),
    LoadCachedTemplateObject; layout Scalar; meaning TemplateSiteIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits TEMPLATE_CACHE_LOAD DISTANT_PRODUCER ROW_HANDLER ROW_ONLY, @ Register, @ fields(ResultRegister, Unused, Unused),
    DefineField; layout Scalar; meaning AtomIndex; js FieldDefinition; class DefineField; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits FIELD_DEFINE INSTANCE_ELEMENT_DEFINE, @ Register, @ fields(Register, Register, CacheSiteIndex),
    ValidateClassHeritage; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits CLASS_HERITAGE_CHECK, @ Register, @ fields(Register, Unused, Unused),
    SetFieldStrict; layout Scalar; meaning AtomIndex; js FieldStore; class Other; staged Property; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits STRICT_STORE NAMED_FIELD_WRITE ROW_ONLY, @ Register, @ fields(Register, Register, CacheSiteIndex),
    SetThisFieldStrict; layout Scalar; meaning AtomIndex; class Other; staged Property; spread_route Other; method_receiver Other; allocation_route Other; step Body; traits THIS_RECEIVER STRICT_STORE THIS_FIELD_STORE ROW_ONLY, @ Register, @ fields(Register, Unused, CacheSiteIndex),
    // The general loop's fast arms dispatch on these with the opcodes above, so they share
    // one dense range of opcode numbers.
    LoadLocalPlain; layout Scalar; meaning LocalSlot; js PlainLocalLoad; class LoadLocalPlain; staged Local; spread_route Other; method_receiver Other; allocation_route Other; traits REGISTER_ROW ROW_HANDLER ACTIVATION_FREE FRAME_LOCAL_LOAD PLAIN_LOCAL_LOAD READS_VARIABLE ACCESSES_LOCAL_SLOT, @ Register, @ fields(ResultRegister, NumericLocalTarget, NumericLocalStoreMarker),
    StoreLocalPlain; layout Scalar; meaning LocalSlot; js PlainLocalStore; class StoreLocalPlain; staged Local; spread_route Other; method_receiver Other; allocation_route Other; traits REGISTER_ROW ROW_HANDLER ACTIVATION_FREE FRAME_LOCAL_STORE PLAIN_LOCAL_STORE ACCESSES_LOCAL_SLOT STORES_LOCAL_SLOT, @ Register, @ fields(Register, OptionalRegister, BooleanFlag),
    JumpTrue; layout Scalar; meaning JumpTarget; flow ConditionalJump; class JumpTrue; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits REGISTER_ROW LEAF_JUMP INLINABLE ACTIVATION_FREE SCALAR_REGION FRAME_ONLY LIFETIME_SAFE JUMPS_ON_TRUE CONDITIONAL_JUMP, @ Register, @ fields(Register, BooleanFlag, Unused),
    // `Call` whose last window argument the instruction before it loaded from the activation's
    // `arguments` binding (`CallPlan::forwards_arguments`).
    CallForwardingArguments; layout CallWindowWithEvalFlags; flow Call; class CallForwardingArguments; staged Call; spread_route Other; method_receiver Other; allocation_route Other; traits FRAME_RETURNABLE CALL_LINK CALLS_POSITIONAL MAKES_CALL, @ Returnable, @ fields(ResultRegister, Register, Register),
    WasmI32Add; layout Scalar; meaning Unused; class WasmI32AddRegister; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Subtract; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Multiply; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32DivideSigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32DivideUnsigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32RemainderSigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32RemainderUnsigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32And; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Or; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Xor; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32ShiftLeft; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32ShiftRightSigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32ShiftRightUnsigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32RotateLeft; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32RotateRight; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Equal; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32NotEqual; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32LessSigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32LessUnsigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32GreaterSigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32GreaterUnsigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32LessEqualSigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32LessEqualUnsigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32GreaterEqualSigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32GreaterEqualUnsigned; layout Scalar; meaning Unused; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32AddImmediate; layout Scalar; meaning WasmI32Immediate; class WasmI32AddImmediate; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32SubtractImmediate; layout Scalar; meaning WasmI32Immediate; class WasmI32SubtractImmediate; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32MultiplyImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32DivideSignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32DivideUnsignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32RemainderSignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32RemainderUnsignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32AndImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32OrImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32XorImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32ShiftLeftImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32ShiftRightSignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32ShiftRightUnsignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32RotateLeftImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32RotateRightImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32EqualImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32NotEqualImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32LessSignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32LessUnsignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32GreaterSignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32GreaterUnsignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32LessEqualSignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32LessEqualUnsignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32GreaterEqualSignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI32GreaterEqualUnsignedImmediate; layout Scalar; meaning WasmI32Immediate; class Other; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    // `(b >>> c) & imm`: a bit-field extraction fused from its two operators.
    WasmI32ShiftRightUnsignedAndImmediate; layout Scalar; meaning WasmI32Immediate; class WasmI32ShiftRightUnsignedAnd; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, SignedConstant),
    // `a = b + c`, then jump when `a` is nonzero: a counted loop's step and test.
    WasmI32AddImmediateJumpNonZero; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmI32AddJump; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(ResultRegister, Register, SignedConstant),
    WasmInstanceBinding; layout Scalar; meaning WasmInstanceSlot; class WasmInstanceBinding; staged WasmState; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER WASM_SETUP_ROW, @ Register, @ fields(ResultRegister, Unused, Unused),
    WasmFillRegisters; layout Scalar; meaning ConstantIndex; class WasmFillRegisters; staged WasmState; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER REGISTER_FILL WASM_SETUP_ROW, @ Register, @ fields(Unused, RegisterWindowBase, RegisterCount),
    WasmSelect; layout RegisterPair; class WasmSelect; staged WasmFloat; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER WASM_SELECT, @ Register, @ fields(ResultRegister, Register, Register),
    WasmJumpI32Zero; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmJumpI32Zero; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Unused, Unused),
    WasmJumpI32NonZero; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmJumpI32NonZero; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Unused, Unused),
    WasmBranchTable; layout Scalar; meaning BranchTableCases; flow BranchTable; class WasmBranchTable; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits ROW_ONLY WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Unused, Unused),
    WasmJumpI32Equal; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32NotEqual; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32LessSigned; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32LessUnsigned; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32GreaterSigned; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32GreaterUnsigned; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32LessEqualSigned; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32LessEqualUnsigned; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32GreaterEqualSigned; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32GreaterEqualUnsigned; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, Register, Unused),
    WasmJumpI32EqualImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmJumpI32EqualImmediate; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32NotEqualImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class WasmJumpI32NotEqualImmediate; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32LessSignedImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32LessUnsignedImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32GreaterSignedImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32GreaterUnsignedImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32LessEqualSignedImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32LessEqualUnsignedImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32GreaterEqualSignedImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmJumpI32GreaterEqualUnsignedImmediate; layout Scalar; meaning JumpTarget; flow ConditionalJump; class Other; staged WasmJump; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Register, SignedConstant, Unused),
    WasmI32Unary; layout Scalar; meaning WasmI32UnaryOperator; class WasmI32Unary; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI64Binary; layout Scalar; meaning WasmI64BinaryOperator; class WasmI64Binary; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER I64_BINARY_FAMILY, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64BinaryImmediate; layout Scalar; meaning WasmI64BinaryOperator; class WasmI64BinaryImmediate; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER I64_BINARY_IMMEDIATE_FAMILY, @ Register, @ fields(ResultRegister, Register, SignedConstant),
    WasmI64Unary; layout Scalar; meaning WasmI64UnaryOperator; class WasmI64Unary; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER I64_UNARY_FAMILY, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI64BinaryRaw; layout Scalar; meaning WasmI64BinaryOperator; class WasmI64BinaryRaw; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM I64_BINARY_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64BinaryImmediateRaw; layout Scalar; meaning WasmI64BinaryOperator; class WasmI64BinaryImmediateRaw; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM I64_BINARY_IMMEDIATE_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, SignedConstant),
    WasmI64UnaryRaw; layout Scalar; meaning WasmI64UnaryOperator; class WasmI64UnaryRaw; staged WasmInt; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM I64_UNARY_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmF64BinaryRaw; layout Scalar; meaning WasmF64BinaryOperator; class WasmFloatBinary64Raw; staged WasmFloat; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM F64_BINARY_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF64UnaryRaw; layout Scalar; meaning WasmF64UnaryOperator; class WasmFloatUnary64Raw; staged WasmFloat; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM F64_UNARY_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmReturn64; layout Scalar; meaning Unused; flow Terminal; class WasmReturn64; staged Flow; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE RAW_FORM RETURN_FAMILY RAW_WORD_OPERANDS, @ Register, @ fields(Register, Unused, Unused),
    WasmScalarConvert; layout Scalar; meaning WasmScalarConversionOperator; class WasmScalarConvert; staged WasmFloat; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmF32Binary; layout Scalar; meaning WasmF32BinaryOperator; class WasmFloatBinary32; staged WasmFloat; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF32Unary; layout Scalar; meaning WasmF32UnaryOperator; class WasmFloatUnary32; staged WasmFloat; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmF64Binary; layout Scalar; meaning WasmF64BinaryOperator; class WasmFloatBinary64; staged WasmFloat; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER F64_BINARY_FAMILY, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF64Unary; layout Scalar; meaning WasmF64UnaryOperator; class WasmFloatUnary64; staged WasmFloat; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER F64_UNARY_FAMILY, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmTableInit; layout RegisterPair; class WasmTableInit; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmIndirectTarget; layout Scalar; meaning WasmSignatureIndex; class WasmIndirectTarget; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED ROW_HANDLER INDIRECT_TARGET_CHECK, @ Register, @ fields(ResultRegister, Register, Register),
    WasmGlobalGet; layout Scalar; meaning Unused; class WasmGlobalGet; staged WasmState; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmGlobalSet; layout Scalar; meaning Unused; class WasmGlobalSet; staged WasmState; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Unused),
    WasmRefFunc; layout Scalar; meaning WasmFunctionIndex; class WasmRefFunc; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER REF_FUNC_CHECK, @ Register, @ fields(ResultRegister, Unused, Unused),
    WasmRefIsNull; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmTableSize; layout Scalar; meaning Unused; class WasmTableSize; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmTableGet; layout Scalar; meaning Unused; class WasmTableGet; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED, @ Register, @ fields(ResultRegister, Register, Register),
    WasmTableSet; layout Scalar; meaning Unused; class WasmTableSet; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmTableGrow; layout RegisterPair; class WasmTableGrow; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED, @ Register, @ fields(ResultRegister, Register, Register),
    WasmTableFill; layout RegisterPair; class WasmTableFill; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmTableCopy; layout RegisterPair; class WasmTableCopy; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmMemoryInit; layout RegisterPair; class WasmMemoryInit; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmMemoryCopy; layout RegisterPair; class WasmMemoryCopy; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE WASM_MEMORY UNROLL_EXCLUDED ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmMemoryFill; layout RegisterPair; class WasmMemoryFill; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE WASM_MEMORY UNROLL_EXCLUDED ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmMemoryAddress; layout Scalar; meaning ConstantIndex; class WasmMemoryAddress; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE WASM_MEMORY ROW_HANDLER WASM_MEMORY_OFFSET_CONSTANT, @ Register, @ fields(ResultRegister, Register, Register),
    WasmMemoryLoad; layout Scalar; meaning WasmMemoryLoadOperator; class WasmMemoryLoad; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE WASM_MEMORY ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmMemoryStore; layout Scalar; meaning WasmMemoryStoreOperator; class WasmMemoryStore; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE WASM_MEMORY ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI32Load; layout Scalar; meaning WasmMemoryOffset; class WasmI32Load; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF32Load; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmF64Load; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Load8S; layout Scalar; meaning WasmMemoryOffset; class WasmI32Load8S; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Load8U; layout Scalar; meaning WasmMemoryOffset; class WasmI32Load8U; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Load16S; layout Scalar; meaning WasmMemoryOffset; class WasmI32Load16S; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Load16U; layout Scalar; meaning WasmMemoryOffset; class WasmI32Load16U; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load8S; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load8U; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load16S; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load16U; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load32S; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI64Load32U; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmI32Store; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI64Store; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmF32Store; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmF64Store; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI32Store8; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI32Store16; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI64Store8; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI64Store16; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmI64Store32; layout Scalar; meaning WasmMemoryOffset; class Other; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(Register, Register, Register),
    WasmMemorySize; layout Scalar; meaning Unused; class WasmMemorySize; staged WasmMemory; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE WASM_MEMORY ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmMemoryGrow; layout Scalar; meaning Unused; class WasmMemoryGrow; staged None; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE UNROLL_EXCLUDED, @ Register, @ fields(ResultRegister, Register, Register),
    WasmUnreachable; layout Scalar; meaning Unused; flow Terminal; class WasmUnreachable; staged None; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Unused, Unused, Unused),
    WasmSimd; layout Scalar; meaning WasmSimdOperator; class WasmSimd; staged WasmVector; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmSimdShuffle; layout Scalar; meaning ConstantIndex; class WasmSimdShuffle; staged WasmVector; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER WASM_SHUFFLE_CONSTANT, @ Register, @ fields(ResultRegister, Register, Register),
    DefinePropertyRecord; layout Scalar; meaning PropertyDefinitionMode; class DefinePropertyRecord; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits PROPERTY_RECORD_DEFINE, @ Register, @ fields(Register, Register, Register),
    WasmRefAsNonNull; layout Scalar; meaning WasmNonNullCheck; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmI31; layout Scalar; meaning WasmI31Operator; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmRefTest; layout Scalar; meaning WasmReferenceTarget; class WasmRefTest; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER REFERENCE_TEST_CHECK, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmRefCast; layout Scalar; meaning WasmReferenceTarget; class WasmRefCast; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER REFERENCE_TEST_CHECK, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmRefEq; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmStructNew; layout Scalar; meaning WasmGcTypeIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmStructNewDefault; layout Scalar; meaning WasmGcTypeIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Unused, Unused),
    WasmStructGet; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER STRUCT_GET_FAMILY, @ Register, @ fields(ResultRegister, Register, StaticOffset),
    WasmStructGetS; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, StaticOffset),
    WasmStructGetU; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, StaticOffset),
    WasmStructSet; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER STRUCT_SET_FAMILY DEFINES_NOTHING, @ Register, @ fields(Register, Register, StaticOffset),
    WasmStructGetRaw; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM STRUCT_GET_FAMILY, @ Register, @ fields(ResultRegister, Register, StaticOffset),
    WasmStructSetRaw; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM STRUCT_SET_FAMILY DEFINES_NOTHING, @ Register, @ fields(Register, Register, StaticOffset),

    WasmArrayNew; layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNew; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER ARRAY_NEW_CHECK, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArrayNewDefault; layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNewDefault; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER ARRAY_NEW_CHECK, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmArrayNewFixed; layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNewFixed; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER ARRAY_NEW_CHECK, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmArrayLen; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),

    WasmArrayGet; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER ARRAY_GET_FAMILY, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArrayGetS; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArrayGetU; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArraySet; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER ARRAY_SET_FAMILY DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmArrayGetRaw; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM ARRAY_GET_FAMILY, @ Register, @ fields(ResultRegister, Register, Register),
    WasmArraySetRaw; layout Scalar; meaning WasmGcField; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER RAW_FORM ARRAY_SET_FAMILY DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmExternalConversion; layout Scalar; meaning WasmExternalConversion; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmArrayFill; layout RegisterPair; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmArrayCopy; layout RegisterPair; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmArrayNewData; layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNewData; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER ARRAY_SEGMENT_CHECK, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmArrayNewElem; layout Scalar; meaning WasmGcTypeIndex; class WasmArrayNewElem; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER ARRAY_SEGMENT_CHECK, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmArrayInitData; layout RegisterPair; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),
    WasmArrayInitElem; layout RegisterPair; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER DEFINES_NOTHING, @ Register, @ fields(Register, Register, Register),

    WasmExceptionNew; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE WASM_EXCEPTION_WINDOW, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmExceptionMatch; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(ResultRegister, Register, Register),
    WasmExceptionPayload; layout Scalar; meaning WasmExceptionFieldIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(ResultRegister, Register, WasmPayloadType),
    WasmThrowRef; layout Scalar; meaning Unused; flow Terminal; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE DEFINES_NOTHING, @ Register, @ fields(Register, Unused, Unused),
    WasmStructNewDesc; layout Scalar; meaning WasmGcTypeIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmStructNewDefaultDesc; layout Scalar; meaning WasmGcTypeIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmRefGetDesc; layout Scalar; meaning WasmGcTypeIndex; class WasmRefGetDesc; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER REF_GET_DESC_CHECK, @ Register, @ fields(ResultRegister, Register, Unused),
    WasmDescriptorTest; layout Scalar; meaning WasmReferenceTarget; class WasmDescriptorTest; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER DESCRIPTOR_REFERENCE_CHECK, @ Register, @ fields(ResultRegister, Register, Register),
    WasmDescriptorCast; layout Scalar; meaning WasmReferenceTarget; class WasmDescriptorCast; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE ROW_HANDLER DESCRIPTOR_REFERENCE_CHECK, @ Register, @ fields(ResultRegister, Register, Register),

    WasmAtomicAccess; layout Scalar; meaning WasmAtomicOperator; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE WASM_ATOMIC_WINDOW, @ Register, @ fields(ResultRegister, RegisterWindowBase, RegisterCount),
    WasmAtomicFence; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE DEFINES_NOTHING, @ Register, @ fields(Unused, Unused, Unused),
    SetFunctionDebugName; layout Scalar; meaning AtomIndex; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane, @ Register, @ fields(Register, Unused, Unused),
    // `arguments.length` and `arguments[key]` of the `arguments` binding in the local slot:
    // an unmaterialized binding answers from the values its activation kept
    // (`Function::kept_arguments`); any other value is read as `GetField` and
    // `GetIndex` read it.
    ArgumentsLength; layout Scalar; meaning LocalSlot; class ArgumentsLength; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits ARGUMENTS_READ FRAME_SLOT_READ DISTANT_PRODUCER ROW_HANDLER ARGUMENTS_LENGTH_READ, @ Register, @ fields(ResultRegister, Unused, Unused),
    ArgumentGet; layout Scalar; meaning LocalSlot; class ArgumentGet; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits ARGUMENTS_READ FRAME_SLOT_READ DISTANT_PRODUCER ROW_HANDLER, @ Register, @ fields(ResultRegister, Register, Unused),
    // `rest.length` and `rest[key]` of a rest parameter read nowhere else (`Function::rest_view`):
    // the values its activation kept past its first `imm` parameters, with no array made.
    // A key other than an index those values hold makes the rest array and reads it.
    // The rest register (`b` of `RestLength`, `c` of `RestGet`) holds `undefined` where the
    // entry kept the values, else the array an entry made, which they then read.
    RestLength; layout Scalar; meaning ArrayLength; class RestLength; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits ROW_HANDLER REST_LENGTH_READ REST_VALUES_READ, @ Register, @ fields(ResultRegister, Register, Unused),
    RestGet; layout Scalar; meaning ArrayLength; class RestGet; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step Lane; traits BOXED_RESULT ROW_HANDLER REST_INDEX_READ REST_VALUES_READ, @ Register, @ fields(ResultRegister, Register, Register),
    // `CallSpread` of a rest parameter `compile::rest_reads` keeps as a view: its window holds
    // the rest register, `undefined` where the entry kept the values passed, which it spreads.
    CallRest; layout SingleArgumentCallWindowWithEvalFlags; flow Call; class CallRest; staged Names; spread_route Rest; method_receiver Other; allocation_route Other; traits CALL_LINK REST_SPREAD_CALL REST_VALUES_READ, @ Returnable, @ fields(ResultRegister, Register, Register),
    // A first-call stub's body: calls its chunk with its arguments and `new.target` (`Vm::call_first_chunk`).
    CallFirstChunk; layout Scalar; meaning Unused; class Other; staged Call; spread_route Other; method_receiver Other; allocation_route Other; traits FIRST_CALL_CHUNK, @ Register, @ fields(ResultRegister, Register, Register),
    // `a` = whether `b`, a base class constructor's fresh receiver, already holds the run of
    // leading constant fields (`ConstantField`) whose defines follow the `JumpTrue` of `a` that
    // skips them: its exact shape is the one the run's first `DefineField` (cache site `c`) found
    // already holding its name, as only a receiver made in the run's layout does
    // (`vm::preshaped_receiver`, `Vm::constant_fields_held`). It reads one cache entry and a
    // shape, and raises nothing; not taking the skip is always exact too, as the defines then
    // write each value over itself (`compile::class::emit_instance_fields`).
    ConstantFieldsHeld; layout Scalar; meaning Unused; class Other; staged Names; spread_route Other; method_receiver Other; allocation_route Other; step LaneResult; traits ROW_HANDLER HELD_FIELDS_TEST, @ Register, @ fields(ResultRegister, Register, CacheSiteIndex),
    WasmSegmentDrop; layout Scalar; meaning WasmInstanceSlot; class WasmSegmentDrop; staged None; spread_route Other; method_receiver Other; allocation_route Other; traits WASM_OPCODE, @ Register, @ fields(Unused, Unused, Unused),
    // Synthetic records only (`LANE_RECORD`): the lane view's prologue records, which no bytecode holds. A frameless activation
    // of a function the JavaScript tier may claim starts at `TierPrologue` (`imm` the function, `a` its parameter
    // count); a specialized body's prologue is `BodyEntry` (`imm` the function, `b` whether it binds `this`).
    // Their staged rows are `Operation::Prologue` and `Operation::BodyEntry` (`staged::prologue`).
    TierPrologue; layout Scalar; meaning Unused; class TierPrologue; staged Lane; spread_route Other; method_receiver Other; allocation_route Other; traits LANE_RECORD, @ Register, @ fields(Unused, Unused, Unused),
    BodyEntry; layout Scalar; meaning Unused; class BodyEntry; staged Lane; spread_route Other; method_receiver Other; allocation_route Other; traits LANE_RECORD, @ Register, @ fields(Unused, Unused, Unused),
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
