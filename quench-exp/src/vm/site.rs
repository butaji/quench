//! Inline-cache sites: one per cached instruction (`d`), in the function's constant buffer.
//!
//! A string-key lookup `t.k` on a table of shape `shape`:
//! - own field: `slot` is k's slot in `shape` (or `NO_SLOT`: the shape has no k); a non-nil slot
//!   value is the answer;
//! - inherited: otherwise the metatable `m` decides. When `m` has shape `mshape`, its `__index` (at
//!   `mslot`) is still `holder`, and `valid` (cleared by any change to the tables the lookup walked
//!   past `m`, which are watching this site), the answer is `value`;
//! - no metatable: nil.
//!
//! A dictionary-mode table (the globals, past `MAX_FIELDS`): `shape` is `DICT_ENTRY`, `slot` the
//! hash entry that held key `holder`; the entry still holding that key with a non-nil value is
//! the answer (a get) or is overwritten (a store). Rehashing moves entries, which the key check
//! sees.
//!
//! A store `t.k = v`: `shape` is t's shape, `slot` k's slot, `next` the shape after adding k (null
//! when k exists); a metatable of shape `mshape` (none recorded: null) has no `__newindex`.

use crate::heap::shape::{NO_SLOT, Shape};
use crate::value::Value;

/// The `shape` of a site caching a dictionary entry: an address no shape has.
pub const DICT_ENTRY: *const Shape = std::ptr::dangling();

#[repr(C)]
pub struct Site {
    pub shape: *const Shape,
    pub slot: u32,
    pub mslot: u32,
    pub mshape: *const Shape,
    pub holder: Value,
    pub value: Value,
    pub next: *const Shape,
    pub valid: bool,
}

impl Site {
    pub const EMPTY: Site = Site {
        shape: std::ptr::null(),
        slot: NO_SLOT,
        mslot: NO_SLOT,
        mshape: std::ptr::null(),
        holder: Value::NIL,
        value: Value::NIL,
        next: std::ptr::null(),
        valid: false,
    };
}
