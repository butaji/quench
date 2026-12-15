//! The VM's RegExp matching state (`RegExpState`).

use super::*;
use quench_edge::ShapeId;
use quench_rows::SlotIndex;

/// RegExp matching state and the layouts RegExp objects were verified in.
#[quench_macros::test_visible]
#[derive(Default)]
pub struct RegExpState {
    /// The strings most recently matched by a RegExp whose search decodes them, most recent
    /// first, each prepared once for repeated matching (`Vm::regexp_subject`).
    pub(super) subjects: regexp::SubjectCache,
    pub(super) matchers: regexp::RegExpMatcherCache,
    /// The header of a new RegExp object of the paired prototype: inline storage in the shape
    /// its own `lastIndex` gives an empty object, as the first one recorded
    /// (`Vm::regexp_from_meta`); derived from shapes, so field-cache invalidation clears it.
    pub(super) object_header: Option<(Value, crate::heap::InlineObjectHeader)>,
    /// A RegExp receiver shape verified to hold an own writable data `lastIndex` at the paired
    /// slot; derived from shapes, so field-cache invalidation clears it.
    pub(super) last_index_layouts: Vec<(ShapeId, SlotIndex)>,
    /// Derived from shapes, so field-cache invalidation clears it.
    pub(super) builtin_layouts: Vec<regexp::RegExpLayout>,
    /// Derived from shapes, so field-cache invalidation clears it.
    pub(super) symbol_layouts: Vec<regexp::RegExpLayout<regexp::SymbolMethod>>,
}
