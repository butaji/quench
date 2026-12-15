//! `kind`: the variant numbers of `Operation` that the dispatchers choose their arms by.

// Keep the complete sequence in stencil builds too, even when some variants
// are absent. The same pairs generate exhaustive matches in the full runtime.
macro_rules! operation_kinds {
    ($emit:ident) => {
        $emit! {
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
            GuardLive => GUARD_LIVE,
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
            CountedLoop => COUNTED_LOOP,
        }
    };
}
#[cfg(not(stencil_build))]
pub(crate) use operation_kinds;

macro_rules! constants {
    ($($variant:ident => $name:ident,)+) => {
        #[repr(u16)]
        enum Ordinal { Any, $($variant,)+ }

        pub const ANY: u16 = Ordinal::Any as u16;
        $(pub const $name: u16 = Ordinal::$variant as u16;)+
    };
}
operation_kinds!(constants);

/// Whether a dispatcher instantiated for `kind` runs an arm of `variants`.
pub(crate) const fn admits(kind: u16, variants: &[u16]) -> bool {
    if kind == ANY {
        return true;
    }
    let mut at = 0;
    while at < variants.len() {
        if variants[at] == kind {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a dispatcher instantiated for `kind` runs a catch-all arm after arms for `variants`.
#[inline]
pub(crate) const fn outside(kind: u16, variants: &[u16]) -> bool {
    kind == ANY || !admits(kind, variants)
}

/// Whether a dispatcher instantiated for `kind` runs a catch-all arm after the arms of every group of `groups`.
pub(crate) const fn outside_groups(kind: u16, groups: &[&[u16]]) -> bool {
    let mut at = 0;
    while at < groups.len() {
        if !outside(kind, groups[at]) {
            return false;
        }
        at += 1;
    }
    true
}
