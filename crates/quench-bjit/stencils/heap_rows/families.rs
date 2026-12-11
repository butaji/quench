//! The family of each heap row kind: which module runs it (`heap_rows::run`).

use super::*;

/// The module that runs a row kind: each family's rows keep their meaning in the module that owns it.
pub(super) enum Family {
    Staged,
    Environment,
    Site,
    Key,
    Name,
    Register,
    Ic,
    Guard,
    Heap,
    Element,
}

/// The family of row `kind`: the staged codes first, then the rows of the object model's environment and sites, and the
/// rest by `keyed_family`. The families are disjoint, so the order only decides which test runs first.
pub(super) const fn family(kind: u8) -> Family {
    if matches!(kind, STAGED_FIRST..=STAGED_LAST) {
        Family::Staged
    } else if matches!(
        kind,
        CAPTURE_ROW
            | CAPTURE_SET_ROW
            | ENV_ROW
            | ENV_SET_ROW
            | ENV_DEFINE_ROW
            | GLOBAL_READ_ROW
            | GLOBAL_STORE_ROW
            | LEXICAL_READ_ROW
            | LEXICAL_WRITE_ROW
            | CALLEE_CAPTURE_ROW
    ) {
        Family::Environment
    } else if matches!(
        kind,
        FIELD_ROW
            | SITE_ROW
            | SITE_STORE_ROW
            | THIS_SITE_ROW
            | THIS_STORE_ROW
            | HELD_ROW
            | LIVE_ROW
            | REALM_ROW
            | CONSTANT_ROW
    ) {
        Family::Site
    } else {
        keyed_family(kind)
    }
}

/// The family of the keyed and named rows, and of the registers; the rest is `value_family`.
const fn keyed_family(kind: u8) -> Family {
    if matches!(
        kind,
        OBJECT_ROW | KEY_ROW | TYPEOF_INDEX_ROW | TYPEOF_STRING_ROW | TYPEOF_IS_ROW | TYPEOF_ISNOT_ROW | INSTANCEOF_ROW | FOR_IN_ROW
    ) {
        Family::Key
    } else if matches!(
        kind,
        ADD_PACKED_ROW
            | ADD_ARENA_ROW
            | ADD_EITHER_ROW
            | THIS_ADD_PACKED_ROW
            | THIS_ADD_ARENA_ROW
            | THIS_ADD_EITHER_ROW
            | NAME_EITHER_ROW
            | NAME_ARENA_ROW
    ) {
        Family::Name
    } else if matches!(
        kind,
        IDENTITY_ROW | THIS_ROW | LOAD_LOCAL_ROW | STORE_LOCAL_ROW | LOAD_CHECKED_ROW | STORE_CHECKED_ROW
    ) {
        Family::Register
    } else {
        value_family(kind)
    }
}

/// The family of the inline-cache, guard, string and allocation rows; every other kind is an element row.
const fn value_family(kind: u8) -> Family {
    if matches!(
        kind,
        IC_GET_ROW
            | IC_GET_HOLDER_ROW
            | IC_SET_ROW
            | IC_SET_INT_ROW
            | IC_PROOF_ROW
            | IC_KNOWN_GET_ROW
            | IC_KNOWN_SET_ROW
            | IC_KNOWN_SET_INT_ROW
            | IC_KNOWN_SET_ADMITTED_ROW
            | IC_KNOWN_SET_INT_ADMITTED_ROW
            | IC_KNOWN_GET_FLAT_ROW
            | IC_KNOWN_SET_FLAT_ROW
            | IC_KNOWN_SET_INT_FLAT_ROW
            | IC_KNOWN_SET_FLAT_ADMITTED_ROW
            | IC_KNOWN_SET_INT_FLAT_ADMITTED_ROW
    ) {
        Family::Ic
    } else if matches!(
        kind,
        DECLARED_ROW | CAPTURE_IDENTITY_ROW | PROTOTYPE_ROW | SHAPE_ROW | SHAPE_FLAT_ROW | STORES_ROW
    ) {
        Family::Guard
    } else if matches!(kind, CHAR_CODE_AT_ROW | PARSE_INT_ROW | EMPTY_OBJECT_ROW | EMPTY_ARRAY_ROW) {
        Family::Heap
    } else {
        Family::Element
    }
}
