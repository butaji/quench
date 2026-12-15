//! `kind`: the variant numbers of `Operation` that the dispatchers choose their arms by.

pub const ANY: u16 = 0;
pub const MOVE: u16 = 1;
pub const LOAD_CONST: u16 = 2;
pub const LOAD_LOCAL_PLAIN: u16 = 3;
pub const STORE_LOCAL_PLAIN: u16 = 4;
pub const LOAD_LOCAL_CHECKED: u16 = 5;
pub const STORE_LOCAL_CHECKED: u16 = 6;
pub const INITIALIZE_LOCAL: u16 = 7;
pub const JUMP: u16 = 8;
pub const JUMP_IF: u16 = 9;
pub const LOAD_THIS: u16 = 10;
pub const LOAD_CALLEE: u16 = 11;
pub const NUMBER: u16 = 12;
pub const REQUIRE_OBJECT_COERCIBLE: u16 = 13;
pub const REQUIRE_ITERATOR_RESULT: u16 = 14;
pub const LOGICAL_NOT: u16 = 15;
pub const TYPEOF_INDEX: u16 = 16;
pub const TYPEOF_TEST: u16 = 17;
pub const TYPEOF_STRING: u16 = 18;
pub const INDEX_WRITE: u16 = 19;
pub const ADD_SITE: u16 = 20;
pub const NAMING_SITE: u16 = 21;
pub const INSTANCE_OF: u16 = 22;
pub const DIRECT_ARRAY: u16 = 23;
pub const ARRAY_LENGTH: u16 = 24;
pub const TYPED_LENGTH: u16 = 25;
pub const ARRAY_APPEND: u16 = 26;
pub const ALLOCATE: u16 = 27;
pub const SUPER_CONST_ARRAY_OBJECT2: u16 = 28;
pub const DEFINE_ELEMENT: u16 = 29;
pub const SAFEPOINT: u16 = 30;
pub const GUARD_IDENTITY: u16 = 31;
// 32 is free: GUARD_LIVE was retired with Heap::Live; numbers are never renumbered.
pub const GUARD_REALM: u16 = 33;
pub const GUARD_DECLARED: u16 = 34;
pub const GUARD_PROTOTYPE: u16 = 35;
pub const GUARD_SHAPE: u16 = 36;
pub const GUARD_STORES: u16 = 37;
pub const BACK_EDGE: u16 = 38;
pub const INDEX_SET_HELPER: u16 = 39;
pub const LOAD_NAME: u16 = 40;
pub const VOID: u16 = 41;
pub const UNARY: u16 = 42;
pub const PROPERTY_KEY: u16 = 43;
pub const EQUALITY: u16 = 44;
pub const BINARY: u16 = 45;
pub const LOAD_ENV_LOCAL: u16 = 46;
pub const STORE_ENV_LOCAL: u16 = 47;
pub const ARGUMENTS_LENGTH: u16 = 48;
pub const ARGUMENT_GET: u16 = 49;
pub const CLONE_ENV: u16 = 50;
pub const GLOBAL_TYPEOF: u16 = 51;
pub const SET_FUNCTION_NAME: u16 = 52;
pub const GLOBAL_WRITE: u16 = 53;
pub const GLOBAL_LEXICAL_LOAD: u16 = 54;
pub const GLOBAL_LEXICAL_STORE: u16 = 55;
pub const PROTOCOL: u16 = 56;
pub const FOR_IN_NEXT: u16 = 57;
pub const ENUMERATED_GET: u16 = 58;
pub const FIELD_STORE_MISS: u16 = 59;
pub const ITERATOR_CLEANUP_PUSH: u16 = 60;
pub const ITERATOR_CLEANUP_POP: u16 = 61;
pub const STRING_CASE_INDEX: u16 = 62;
pub const SUSPEND: u16 = 63;
pub const NOP: u16 = 64;
pub const GET_FIELD: u16 = 65;
pub const SET_FIELD: u16 = 66;
pub const STORE_FIELD: u16 = 67;
pub const FIELD_GET_HOST: u16 = 68;
pub const FIELD_ADD: u16 = 69;
pub const DELETE: u16 = 70;
pub const INDEX_GET_HOST: u16 = 71;
pub const CALL: u16 = 72;
pub const SPREAD_CALL: u16 = 73;
pub const SUPER_CALL: u16 = 74;
pub const RETURN: u16 = 75;
pub const THROW: u16 = 76;
pub const ELEMENT_READ: u16 = 77;
pub const ELEMENT_READ_OPERAND: u16 = 78;
pub const INC_DEC_LOCAL: u16 = 79;
pub const ELEMENT_WRITE: u16 = 80;
pub const LOAD_CAPTURE: u16 = 81;
pub const STORE_CAPTURE: u16 = 82;
pub const COMPARE_JUMP: u16 = 83;
pub const WASM_FLOAT: u16 = 84;
pub const WASM_INT: u16 = 85;
pub const WASM_JUMP: u16 = 86;
pub const BRANCH_TABLE: u16 = 87;
pub const WASM_STATE: u16 = 88;
pub const WASM_ACCESS: u16 = 89;
pub const WASM_VECTOR: u16 = 90;
pub const PROLOGUE: u16 = 91;
pub const BODY_ENTRY: u16 = 92;
pub const COUNTED_LOOP: u16 = 93;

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
