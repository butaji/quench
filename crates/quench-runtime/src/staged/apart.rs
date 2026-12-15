//! `step` taken apart by operation kind (`step_apart`): one out-of-line instance of `step_of` per kind, for a tier
//! that runs every operation through one call site. Inlined there, the whole of `step` was one 367 KB function
//! (`compiled::lane_region::Lowering::step_with`, the u-jit's lowering), compiled by one LLVM thread on every edit to
//! any staged rule; apart, an edit recompiles the kinds whose arms reach it, spread over `SHARDS` codegen units.
use super::operation::kind;
use super::*;

/// Every `Operation` variant with its kind, the variant's place in the enum counted from 1: the one table `kind`
/// is generated from, so a variant is listed once and a new variant fails to compile until it has a kind.
macro_rules! kind_of_each {
    ($($variant:ident => $kind:ident),* $(,)?) => {
        /// The operation's kind (`operation::kind`): the variant's place in the enum, counted from 1.
        pub const fn kind(&self) -> u16 {
            match self {
                $(Operation::$variant { .. } => kind::$kind,)*
            }
        }
    };
}

impl<W, P> Operation<W, P> {
    kind_of_each! {
        Move => MOVE,
        LoadConst => LOAD_CONST,
        LoadLocalPlain => LOAD_LOCAL_PLAIN,
        StoreLocalPlain => STORE_LOCAL_PLAIN,
        LoadLocalChecked => LOAD_LOCAL_CHECKED,
        StoreLocalChecked => STORE_LOCAL_CHECKED,
        InitializeLocal => INITIALIZE_LOCAL,
        Jump => JUMP,
        JumpIf => JUMP_IF,
        LoadThis => LOAD_THIS,
        LoadCallee => LOAD_CALLEE,
        Number => NUMBER,
        RequireObjectCoercible => REQUIRE_OBJECT_COERCIBLE,
        RequireIteratorResult => REQUIRE_ITERATOR_RESULT,
        LogicalNot => LOGICAL_NOT,
        TypeofIndex => TYPEOF_INDEX,
        TypeofTest => TYPEOF_TEST,
        TypeofString => TYPEOF_STRING,
        IndexWrite => INDEX_WRITE,
        AddSite => ADD_SITE,
        NamingSite => NAMING_SITE,
        InstanceOf => INSTANCE_OF,
        DirectArray => DIRECT_ARRAY,
        ArrayLength => ARRAY_LENGTH,
        TypedLength => TYPED_LENGTH,
        ArrayAppend => ARRAY_APPEND,
        Allocate => ALLOCATE,
        SuperConstArrayObject2 => SUPER_CONST_ARRAY_OBJECT2,
        DefineElement => DEFINE_ELEMENT,
        Safepoint => SAFEPOINT,
        GuardIdentity => GUARD_IDENTITY,
        GuardRealm => GUARD_REALM,
        GuardDeclared => GUARD_DECLARED,
        GuardPrototype => GUARD_PROTOTYPE,
        GuardShape => GUARD_SHAPE,
        GuardStores => GUARD_STORES,
        BackEdge => BACK_EDGE,
        IndexSetHelper => INDEX_SET_HELPER,
        LoadName => LOAD_NAME,
        Void => VOID,
        Unary => UNARY,
        PropertyKey => PROPERTY_KEY,
        Equality => EQUALITY,
        Binary => BINARY,
        LoadEnvLocal => LOAD_ENV_LOCAL,
        StoreEnvLocal => STORE_ENV_LOCAL,
        ArgumentsLength => ARGUMENTS_LENGTH,
        ArgumentGet => ARGUMENT_GET,
        CloneEnv => CLONE_ENV,
        GlobalTypeof => GLOBAL_TYPEOF,
        SetFunctionName => SET_FUNCTION_NAME,
        GlobalWrite => GLOBAL_WRITE,
        GlobalLexicalLoad => GLOBAL_LEXICAL_LOAD,
        GlobalLexicalStore => GLOBAL_LEXICAL_STORE,
        Protocol => PROTOCOL,
        ForInNext => FOR_IN_NEXT,
        EnumeratedGet => ENUMERATED_GET,
        FieldStoreMiss => FIELD_STORE_MISS,
        IteratorCleanupPush => ITERATOR_CLEANUP_PUSH,
        IteratorCleanupPop => ITERATOR_CLEANUP_POP,
        StringCaseIndex => STRING_CASE_INDEX,
        Suspend => SUSPEND,
        Nop => NOP,
        GetField => GET_FIELD,
        SetField => SET_FIELD,
        StoreField => STORE_FIELD,
        FieldGetHost => FIELD_GET_HOST,
        FieldAdd => FIELD_ADD,
        Delete => DELETE,
        IndexGetHost => INDEX_GET_HOST,
        Call => CALL,
        SpreadCall => SPREAD_CALL,
        SuperCall => SUPER_CALL,
        Return => RETURN,
        Throw => THROW,
        ElementRead => ELEMENT_READ,
        ElementReadOperand => ELEMENT_READ_OPERAND,
        IncDecLocal => INC_DEC_LOCAL,
        ElementWrite => ELEMENT_WRITE,
        LoadCapture => LOAD_CAPTURE,
        StoreCapture => STORE_CAPTURE,
        CompareJump => COMPARE_JUMP,
        WasmFloat => WASM_FLOAT,
        WasmInt => WASM_INT,
        WasmJump => WASM_JUMP,
        BranchTable => BRANCH_TABLE,
        WasmState => WASM_STATE,
        WasmAccess => WASM_ACCESS,
        WasmVector => WASM_VECTOR,
        Prologue => PROLOGUE,
        BodyEntry => BODY_ENTRY,
    }
}

/// One shard instance per kind, in kind order: the table of `shard_table!(S, F; KINDS...)`.
macro_rules! shard_table {
    ($stage:ty, $frame:ty; $($kind:ident)*) => {
        const { &[$(shard::<{ kind::$kind }, $stage, $frame>()),*] }
    };
}

/// `step` for any operation, as the out-of-line `step_of` instance of its kind.
#[inline(always)]
pub fn step_apart<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let kinds: &[fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control>] = shard_table!(
        S,
        F;
        MOVE LOAD_CONST LOAD_LOCAL_PLAIN STORE_LOCAL_PLAIN LOAD_LOCAL_CHECKED
        STORE_LOCAL_CHECKED INITIALIZE_LOCAL JUMP JUMP_IF LOAD_THIS LOAD_CALLEE NUMBER
        REQUIRE_OBJECT_COERCIBLE REQUIRE_ITERATOR_RESULT LOGICAL_NOT TYPEOF_INDEX TYPEOF_TEST
        TYPEOF_STRING INDEX_WRITE ADD_SITE NAMING_SITE INSTANCE_OF DIRECT_ARRAY ARRAY_LENGTH
        TYPED_LENGTH ARRAY_APPEND ALLOCATE SUPER_CONST_ARRAY_OBJECT2 DEFINE_ELEMENT SAFEPOINT
        GUARD_IDENTITY GUARD_REALM GUARD_DECLARED GUARD_PROTOTYPE GUARD_SHAPE
        GUARD_STORES BACK_EDGE INDEX_SET_HELPER LOAD_NAME VOID UNARY PROPERTY_KEY EQUALITY
        BINARY LOAD_ENV_LOCAL STORE_ENV_LOCAL ARGUMENTS_LENGTH ARGUMENT_GET CLONE_ENV
        GLOBAL_TYPEOF SET_FUNCTION_NAME GLOBAL_WRITE GLOBAL_LEXICAL_LOAD GLOBAL_LEXICAL_STORE
        PROTOCOL FOR_IN_NEXT ENUMERATED_GET FIELD_STORE_MISS ITERATOR_CLEANUP_PUSH
        ITERATOR_CLEANUP_POP STRING_CASE_INDEX SUSPEND NOP GET_FIELD SET_FIELD STORE_FIELD
        FIELD_GET_HOST FIELD_ADD DELETE INDEX_GET_HOST CALL SPREAD_CALL SUPER_CALL RETURN THROW
        ELEMENT_READ ELEMENT_READ_OPERAND INC_DEC_LOCAL ELEMENT_WRITE LOAD_CAPTURE
        STORE_CAPTURE COMPARE_JUMP WASM_FLOAT WASM_INT WASM_JUMP BRANCH_TABLE WASM_STATE
        WASM_ACCESS WASM_VECTOR PROLOGUE BODY_ENTRY
    );
    kinds[usize::from(operation.kind()) - 1](stage, frame, operation)
}

/// Kind `K`'s instance, in shard module `K % SHARDS`: instances of one generic function share a codegen unit.
const fn shard<const K: u16, S: NumericStage, F: NumericFrame<S>>()
-> fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> {
    let steps: [fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control>;
        SHARDS as usize] = [
        s0::step::<K, S, F>,
        s1::step::<K, S, F>,
        s2::step::<K, S, F>,
        s3::step::<K, S, F>,
        s4::step::<K, S, F>,
        s5::step::<K, S, F>,
        s6::step::<K, S, F>,
        s7::step::<K, S, F>,
    ];
    steps[(K % SHARDS) as usize]
}

const SHARDS: u16 = 8;

macro_rules! shards { ($($shard:ident)*) => { $(mod $shard {
    use super::*;
    #[inline(never)]
    pub(super) fn step<const K: u16, S: NumericStage, F: NumericFrame<S>>(stage: &mut S, frame: &mut F, operation: Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> {
        super::step_of::<K, S, F>(stage, frame, operation)
    }
})* }; }
shards!(s0 s1 s2 s3 s4 s5 s6 s7);
