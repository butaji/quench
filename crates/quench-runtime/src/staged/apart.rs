//! `step` taken apart by operation kind (`step_apart`): one out-of-line instance of `step_of` per kind, for a tier
//! that runs every operation through one call site. Inlined there, the whole of `step` was one 367 KB function
//! (`compiled::lane_region::Lowering::step_with`, the u-jit's lowering), compiled by one LLVM thread on every edit to
//! any staged rule; apart, an edit recompiles the kinds whose arms reach it, spread over `SHARDS` codegen units.
use super::operation::kind;
use super::*;

impl<W, P> Operation<W, P> {
    /// The operation's kind (`operation::kind`): the variant's place in the enum, counted from 1.
    pub const fn kind(&self) -> u16 {
        match self {
            Operation::Move { .. } => kind::MOVE,
            Operation::LoadConst { .. } => kind::LOAD_CONST,
            Operation::LoadLocalPlain { .. } => kind::LOAD_LOCAL_PLAIN,
            Operation::StoreLocalPlain { .. } => kind::STORE_LOCAL_PLAIN,
            Operation::LoadLocalChecked { .. } => kind::LOAD_LOCAL_CHECKED,
            Operation::StoreLocalChecked { .. } => kind::STORE_LOCAL_CHECKED,
            Operation::InitializeLocal { .. } => kind::INITIALIZE_LOCAL,
            Operation::Jump { .. } => kind::JUMP,
            Operation::JumpIf { .. } => kind::JUMP_IF,
            _ => self.kind_part_2(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 2).
    const fn kind_part_2(&self) -> u16 {
        match self {
            Operation::LoadThis { .. } => kind::LOAD_THIS,
            Operation::LoadCallee { .. } => kind::LOAD_CALLEE,
            Operation::Number { .. } => kind::NUMBER,
            Operation::RequireObjectCoercible { .. } => kind::REQUIRE_OBJECT_COERCIBLE,
            Operation::RequireIteratorResult { .. } => kind::REQUIRE_ITERATOR_RESULT,
            Operation::LogicalNot { .. } => kind::LOGICAL_NOT,
            Operation::TypeofIndex { .. } => kind::TYPEOF_INDEX,
            Operation::TypeofTest { .. } => kind::TYPEOF_TEST,
            Operation::TypeofString { .. } => kind::TYPEOF_STRING,
            _ => self.kind_part_3(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 3).
    const fn kind_part_3(&self) -> u16 {
        match self {
            Operation::IndexWrite { .. } => kind::INDEX_WRITE,
            Operation::AddSite { .. } => kind::ADD_SITE,
            Operation::NamingSite { .. } => kind::NAMING_SITE,
            Operation::InstanceOf { .. } => kind::INSTANCE_OF,
            Operation::DirectArray { .. } => kind::DIRECT_ARRAY,
            Operation::ArrayLength { .. } => kind::ARRAY_LENGTH,
            Operation::TypedLength { .. } => kind::TYPED_LENGTH,
            Operation::ArrayAppend { .. } => kind::ARRAY_APPEND,
            Operation::Allocate { .. } => kind::ALLOCATE,
            _ => self.kind_part_4(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 4).
    const fn kind_part_4(&self) -> u16 {
        match self {
            Operation::SuperConstArrayObject2 { .. } => kind::SUPER_CONST_ARRAY_OBJECT2,
            Operation::DefineElement { .. } => kind::DEFINE_ELEMENT,
            Operation::Safepoint { .. } => kind::SAFEPOINT,
            Operation::GuardIdentity { .. } => kind::GUARD_IDENTITY,
            Operation::GuardLive { .. } => kind::GUARD_LIVE,
            Operation::GuardRealm { .. } => kind::GUARD_REALM,
            Operation::GuardDeclared { .. } => kind::GUARD_DECLARED,
            Operation::GuardPrototype { .. } => kind::GUARD_PROTOTYPE,
            Operation::GuardShape { .. } => kind::GUARD_SHAPE,
            _ => self.kind_part_5(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 5).
    const fn kind_part_5(&self) -> u16 {
        match self {
            Operation::GuardStores { .. } => kind::GUARD_STORES,
            Operation::BackEdge { .. } => kind::BACK_EDGE,
            Operation::IndexSetHelper { .. } => kind::INDEX_SET_HELPER,
            Operation::LoadName { .. } => kind::LOAD_NAME,
            Operation::Void { .. } => kind::VOID,
            Operation::Unary { .. } => kind::UNARY,
            Operation::PropertyKey { .. } => kind::PROPERTY_KEY,
            Operation::Equality { .. } => kind::EQUALITY,
            Operation::Binary { .. } => kind::BINARY,
            _ => self.kind_part_6(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 6).
    const fn kind_part_6(&self) -> u16 {
        match self {
            Operation::LoadEnvLocal { .. } => kind::LOAD_ENV_LOCAL,
            Operation::StoreEnvLocal { .. } => kind::STORE_ENV_LOCAL,
            Operation::ArgumentsLength { .. } => kind::ARGUMENTS_LENGTH,
            Operation::ArgumentGet { .. } => kind::ARGUMENT_GET,
            Operation::CloneEnv { .. } => kind::CLONE_ENV,
            Operation::GlobalTypeof { .. } => kind::GLOBAL_TYPEOF,
            Operation::SetFunctionName { .. } => kind::SET_FUNCTION_NAME,
            Operation::GlobalWrite { .. } => kind::GLOBAL_WRITE,
            Operation::GlobalLexicalLoad { .. } => kind::GLOBAL_LEXICAL_LOAD,
            _ => self.kind_part_7(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 7).
    const fn kind_part_7(&self) -> u16 {
        match self {
            Operation::GlobalLexicalStore { .. } => kind::GLOBAL_LEXICAL_STORE,
            Operation::Protocol { .. } => kind::PROTOCOL,
            Operation::ForInNext { .. } => kind::FOR_IN_NEXT,
            Operation::EnumeratedGet { .. } => kind::ENUMERATED_GET,
            Operation::FieldStoreMiss { .. } => kind::FIELD_STORE_MISS,
            Operation::IteratorCleanupPush { .. } => kind::ITERATOR_CLEANUP_PUSH,
            Operation::IteratorCleanupPop { .. } => kind::ITERATOR_CLEANUP_POP,
            Operation::StringCaseIndex { .. } => kind::STRING_CASE_INDEX,
            Operation::Suspend { .. } => kind::SUSPEND,
            _ => self.kind_part_8(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 8).
    const fn kind_part_8(&self) -> u16 {
        match self {
            Operation::Nop { .. } => kind::NOP,
            Operation::GetField { .. } => kind::GET_FIELD,
            Operation::SetField { .. } => kind::SET_FIELD,
            Operation::StoreField { .. } => kind::STORE_FIELD,
            Operation::FieldGetHost { .. } => kind::FIELD_GET_HOST,
            Operation::FieldAdd { .. } => kind::FIELD_ADD,
            Operation::Delete { .. } => kind::DELETE,
            Operation::IndexGetHost { .. } => kind::INDEX_GET_HOST,
            Operation::Call { .. } => kind::CALL,
            _ => self.kind_part_9(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 9).
    const fn kind_part_9(&self) -> u16 {
        match self {
            Operation::SpreadCall { .. } => kind::SPREAD_CALL,
            Operation::SuperCall { .. } => kind::SUPER_CALL,
            Operation::Return { .. } => kind::RETURN,
            Operation::Throw { .. } => kind::THROW,
            Operation::ElementRead { .. } => kind::ELEMENT_READ,
            Operation::ElementReadOperand { .. } => kind::ELEMENT_READ_OPERAND,
            Operation::IncDecLocal { .. } => kind::INC_DEC_LOCAL,
            Operation::ElementWrite { .. } => kind::ELEMENT_WRITE,
            Operation::LoadCapture { .. } => kind::LOAD_CAPTURE,
            _ => self.kind_part_10(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 10).
    const fn kind_part_10(&self) -> u16 {
        match self {
            Operation::StoreCapture { .. } => kind::STORE_CAPTURE,
            Operation::CompareJump { .. } => kind::COMPARE_JUMP,
            Operation::WasmFloat { .. } => kind::WASM_FLOAT,
            Operation::WasmInt { .. } => kind::WASM_INT,
            Operation::WasmJump { .. } => kind::WASM_JUMP,
            Operation::BranchTable { .. } => kind::BRANCH_TABLE,
            Operation::WasmState { .. } => kind::WASM_STATE,
            Operation::WasmAccess { .. } => kind::WASM_ACCESS,
            Operation::WasmVector { .. } => kind::WASM_VECTOR,
            _ => self.kind_part_11(),
        }
    }

    /// The kinds of the next run of operations in the enum (`kind`'s part 11).
    const fn kind_part_11(&self) -> u16 {
        match self {
            Operation::Prologue { .. } => kind::PROLOGUE,
            Operation::BodyEntry { .. } => kind::BODY_ENTRY,
            _ => unreachable!(),
        }
    }
}

/// `step` for any operation, as the out-of-line `step_of` instance of its kind.
#[inline(always)]
pub fn step_apart<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let kinds: &[fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control>] = const {
        &[
            shard::<{ kind::MOVE }, S, F>(),
            shard::<{ kind::LOAD_CONST }, S, F>(),
            shard::<{ kind::LOAD_LOCAL_PLAIN }, S, F>(),
            shard::<{ kind::STORE_LOCAL_PLAIN }, S, F>(),
            shard::<{ kind::LOAD_LOCAL_CHECKED }, S, F>(),
            shard::<{ kind::STORE_LOCAL_CHECKED }, S, F>(),
            shard::<{ kind::INITIALIZE_LOCAL }, S, F>(),
            shard::<{ kind::JUMP }, S, F>(),
            shard::<{ kind::JUMP_IF }, S, F>(),
            shard::<{ kind::LOAD_THIS }, S, F>(),
            shard::<{ kind::LOAD_CALLEE }, S, F>(),
            shard::<{ kind::NUMBER }, S, F>(),
            shard::<{ kind::REQUIRE_OBJECT_COERCIBLE }, S, F>(),
            shard::<{ kind::REQUIRE_ITERATOR_RESULT }, S, F>(),
            shard::<{ kind::LOGICAL_NOT }, S, F>(),
            shard::<{ kind::TYPEOF_INDEX }, S, F>(),
            shard::<{ kind::TYPEOF_TEST }, S, F>(),
            shard::<{ kind::TYPEOF_STRING }, S, F>(),
            shard::<{ kind::INDEX_WRITE }, S, F>(),
            shard::<{ kind::ADD_SITE }, S, F>(),
            shard::<{ kind::NAMING_SITE }, S, F>(),
            shard::<{ kind::INSTANCE_OF }, S, F>(),
            shard::<{ kind::DIRECT_ARRAY }, S, F>(),
            shard::<{ kind::ARRAY_LENGTH }, S, F>(),
            shard::<{ kind::TYPED_LENGTH }, S, F>(),
            shard::<{ kind::ARRAY_APPEND }, S, F>(),
            shard::<{ kind::ALLOCATE }, S, F>(),
            shard::<{ kind::SUPER_CONST_ARRAY_OBJECT2 }, S, F>(),
            shard::<{ kind::DEFINE_ELEMENT }, S, F>(),
            shard::<{ kind::SAFEPOINT }, S, F>(),
            shard::<{ kind::GUARD_IDENTITY }, S, F>(),
            shard::<{ kind::GUARD_LIVE }, S, F>(),
            shard::<{ kind::GUARD_REALM }, S, F>(),
            shard::<{ kind::GUARD_DECLARED }, S, F>(),
            shard::<{ kind::GUARD_PROTOTYPE }, S, F>(),
            shard::<{ kind::GUARD_SHAPE }, S, F>(),
            shard::<{ kind::GUARD_STORES }, S, F>(),
            shard::<{ kind::BACK_EDGE }, S, F>(),
            shard::<{ kind::INDEX_SET_HELPER }, S, F>(),
            shard::<{ kind::LOAD_NAME }, S, F>(),
            shard::<{ kind::VOID }, S, F>(),
            shard::<{ kind::UNARY }, S, F>(),
            shard::<{ kind::PROPERTY_KEY }, S, F>(),
            shard::<{ kind::EQUALITY }, S, F>(),
            shard::<{ kind::BINARY }, S, F>(),
            shard::<{ kind::LOAD_ENV_LOCAL }, S, F>(),
            shard::<{ kind::STORE_ENV_LOCAL }, S, F>(),
            shard::<{ kind::ARGUMENTS_LENGTH }, S, F>(),
            shard::<{ kind::ARGUMENT_GET }, S, F>(),
            shard::<{ kind::CLONE_ENV }, S, F>(),
            shard::<{ kind::GLOBAL_TYPEOF }, S, F>(),
            shard::<{ kind::SET_FUNCTION_NAME }, S, F>(),
            shard::<{ kind::GLOBAL_WRITE }, S, F>(),
            shard::<{ kind::GLOBAL_LEXICAL_LOAD }, S, F>(),
            shard::<{ kind::GLOBAL_LEXICAL_STORE }, S, F>(),
            shard::<{ kind::PROTOCOL }, S, F>(),
            shard::<{ kind::FOR_IN_NEXT }, S, F>(),
            shard::<{ kind::ENUMERATED_GET }, S, F>(),
            shard::<{ kind::FIELD_STORE_MISS }, S, F>(),
            shard::<{ kind::ITERATOR_CLEANUP_PUSH }, S, F>(),
            shard::<{ kind::ITERATOR_CLEANUP_POP }, S, F>(),
            shard::<{ kind::STRING_CASE_INDEX }, S, F>(),
            shard::<{ kind::SUSPEND }, S, F>(),
            shard::<{ kind::NOP }, S, F>(),
            shard::<{ kind::GET_FIELD }, S, F>(),
            shard::<{ kind::SET_FIELD }, S, F>(),
            shard::<{ kind::STORE_FIELD }, S, F>(),
            shard::<{ kind::FIELD_GET_HOST }, S, F>(),
            shard::<{ kind::FIELD_ADD }, S, F>(),
            shard::<{ kind::DELETE }, S, F>(),
            shard::<{ kind::INDEX_GET_HOST }, S, F>(),
            shard::<{ kind::CALL }, S, F>(),
            shard::<{ kind::SPREAD_CALL }, S, F>(),
            shard::<{ kind::SUPER_CALL }, S, F>(),
            shard::<{ kind::RETURN }, S, F>(),
            shard::<{ kind::THROW }, S, F>(),
            shard::<{ kind::ELEMENT_READ }, S, F>(),
            shard::<{ kind::ELEMENT_READ_OPERAND }, S, F>(),
            shard::<{ kind::INC_DEC_LOCAL }, S, F>(),
            shard::<{ kind::ELEMENT_WRITE }, S, F>(),
            shard::<{ kind::LOAD_CAPTURE }, S, F>(),
            shard::<{ kind::STORE_CAPTURE }, S, F>(),
            shard::<{ kind::COMPARE_JUMP }, S, F>(),
            shard::<{ kind::WASM_FLOAT }, S, F>(),
            shard::<{ kind::WASM_INT }, S, F>(),
            shard::<{ kind::WASM_JUMP }, S, F>(),
            shard::<{ kind::BRANCH_TABLE }, S, F>(),
            shard::<{ kind::WASM_STATE }, S, F>(),
            shard::<{ kind::WASM_ACCESS }, S, F>(),
            shard::<{ kind::WASM_VECTOR }, S, F>(),
            shard::<{ kind::PROLOGUE }, S, F>(),
            shard::<{ kind::BODY_ENTRY }, S, F>(),
        ]
    };
    kinds[usize::from(operation.kind()) - 1](stage, frame, operation)
}

/// Kind `K`'s instance, in shard module `K % SHARDS`: instances of one generic function share a codegen unit.
const fn shard<const K: u16, S: NumericStage, F: NumericFrame<S>>()
-> fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> {
    match K % SHARDS {
        0 => s0::step::<K, S, F>,
        1 => s1::step::<K, S, F>,
        2 => s2::step::<K, S, F>,
        3 => s3::step::<K, S, F>,
        4 => s4::step::<K, S, F>,
        5 => s5::step::<K, S, F>,
        6 => s6::step::<K, S, F>,
        _ => s7::step::<K, S, F>,
    }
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
