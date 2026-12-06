//! The row kinds each family module answers, and the heap rows' own groups.

use super::*;

/// The kinds each family module answers, and this file's own groups: the predicates the routers below
/// test in `if const`, so a stencil compiles the one arm its kind takes and nothing of the others.
pub(super) const fn environment_kind(kind: u8) -> bool {
    matches!(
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
    )
}

pub(super) const fn site_kind(kind: u8) -> bool {
    matches!(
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
    )
}

pub(super) const fn key_kind(kind: u8) -> bool {
    matches!(
        kind,
        OBJECT_ROW
            | KEY_ROW
            | TYPEOF_INDEX_ROW
            | TYPEOF_STRING_ROW
            | TYPEOF_IS_ROW
            | TYPEOF_ISNOT_ROW
            | INSTANCEOF_ROW
            | FOR_IN_ROW
    )
}

pub(super) const fn name_kind(kind: u8) -> bool {
    matches!(
        kind,
        ADD_PACKED_ROW
            | ADD_ARENA_ROW
            | ADD_EITHER_ROW
            | THIS_ADD_PACKED_ROW
            | THIS_ADD_ARENA_ROW
            | THIS_ADD_EITHER_ROW
            | NAME_EITHER_ROW
            | NAME_ARENA_ROW
    )
}

pub(super) const fn register_kind(kind: u8) -> bool {
    matches!(
        kind,
        IDENTITY_ROW
            | THIS_ROW
            | LOAD_LOCAL_ROW
            | STORE_LOCAL_ROW
            | LOAD_CHECKED_ROW
            | STORE_CHECKED_ROW
    )
}

pub(super) const fn inline_cache_kind(kind: u8) -> bool {
    matches!(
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
    )
}
