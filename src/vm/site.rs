//! Inline-cache sites: one per cached instruction (`d`), in the function's constant buffer.
//!
//! A site holds `WAYS` entries (ways), one per receiver shape it has seen. Way 0 is the first
//! shape's entry and is checked first, so a monomorphic site costs what one entry did; a later
//! shape fills way 1 (`Site::fill`). A way answers for its own shape:
//!
//! A string-key lookup `t.k` on a table of shape `shape`:
//! - own field: `slot` is k's slot in `shape` (or `NO_SLOT`: the shape has no k); a non-nil slot
//!   value is the answer;
//! - inherited: otherwise the metatable `m` decides. When `m` has shape `mshape` and its `__index`
//!   (at `mslot`) is still `holder` (facts of each receiver: objects often have metatables of their
//!   own), the answer is `value` while the tables the lookup walked past `m` are unchanged. Those
//!   watch the site: a QuenchCode program's site is cleared (`Site::forget`) when one changes; a
//!   cell's site specializes its cell to the op's `Fact::Proto` variant, which reads the way's
//!   `value` with no validity check, and the change reverts the cell to the generic handler and
//!   clears the site (`depend.rs`);
//! - no metatable: nil.
//!
//! A dictionary-mode table (the globals, past `MAX_FIELDS`): way 0's `shape` is `DICT_ENTRY`, its
//! `slot` the hash entry that held key `holder`; the entry still holding that key with a non-nil
//! value is the answer (a get) or is overwritten (a store). Rehashing moves entries, which the key
//! check sees.
//!
//! A store `t.k = v` (way 0 only): `shape` is t's shape, `slot` k's slot, the site's `next` the
//! shape after adding k (null when k exists); a metatable of shape `mshape` (none recorded: null)
//! has no `__newindex`.

use crate::heap::shape::{NO_SLOT, Shape};
use crate::value::{TAG_CONST, TAG_STR, Value};

/// The facts a cell's handler is specialized to (`ops::specialized`): the run stage's variants.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fact {
    /// The key is absent from the receiver's shape and found through its metatable.
    Proto,
    /// The cell's constant equals only itself (nil, a boolean, an interned string): equality with
    /// it is identity. A load-time fact (`Fact::of_constant`).
    Identity,
    /// The cell's constant is a float: arithmetic with it needs only the other operand's kind.
    Float,
    /// The receiver's shape has the key's slot: set, it answers; unset (nil), the metatable does.
    ProtoUnset,
    /// The cell's count (b) is 0: its values run to the top. A load-time fact (`Fact::of_ins`).
    Open,
}

/// The `shape` of a site caching a dictionary entry: an address no shape has.
pub const DICT_ENTRY: *const Shape = std::ptr::dangling();

/// The entries a site holds: one per receiver shape it has seen.
pub const WAYS: usize = 2;

/// One cached receiver shape (see the module docs).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Way {
    pub shape: *const Shape,
    pub slot: u32,
    pub mslot: u32,
    pub mshape: *const Shape,
    pub holder: Value,
    pub value: Value,
}

#[repr(C)]
pub struct Site {
    pub ways: [Way; WAYS],
    pub next: *const Shape,
}

impl Fact {
    /// Every fact, for the tables indexed by one.
    pub const ALL: [Fact; 5] = [Fact::Proto, Fact::Identity, Fact::Float, Fact::ProtoUnset, Fact::Open];
    /// `ALL` holds every fact in declaration order: a table indexed by `fact as usize` covers it.
    const _COMPLETE: () = assert!(Fact::ALL.len() == Fact::Open as usize + 1);

    /// The load-time fact a cell's constant proves, if any.
    pub fn of_constant(k: Value) -> Option<Fact> {
        if k.is(TAG_CONST) || k.is(TAG_STR) {
            Some(Fact::Identity)
        } else if k.is_float() {
            Some(Fact::Float)
        } else {
            None
        }
    }
}

impl Site {
    pub const EMPTY: Site = Site { ways: [Way::EMPTY; WAYS], next: std::ptr::null() };

    /// Caches `w` for its shape: the way already holding that shape, else an empty way, else way 1
    /// (way 0 stays the first shape's, so a second shape never evicts the monomorphic entry).
    pub fn fill(&mut self, w: Way) {
        let i = if self.ways[0].shape == w.shape || self.ways[0].shape.is_null() { 0 } else { 1 };
        self.ways[i] = w;
    }

    /// Makes way 1 the first way: its shape hit after way 0 missed, so it is the one in use now.
    pub fn promote(&mut self) {
        self.ways.swap(0, 1);
    }

    /// Clears every way: a dependency of one changed, so no cached answer is trusted until refilled.
    pub fn forget(&mut self) {
        self.ways = [Way::EMPTY; WAYS];
    }

    /// Clears the ways a cell specialized to `fact` must not read: the `Proto` variant reads each
    /// way with no slot check (an inherited way, `slot` NO_SLOT), the `ProtoUnset` variant reads
    /// each way's slot (`slot` a real slot). The handler reads every way, so one kind only.
    pub fn keep(&mut self, fact: Fact) {
        for w in &mut self.ways {
            if (w.slot == NO_SLOT) != (fact == Fact::Proto) {
                *w = Way::EMPTY;
            }
        }
    }
}

impl Way {
    pub const EMPTY: Way = Way {
        shape: std::ptr::null(),
        slot: NO_SLOT,
        mslot: NO_SLOT,
        mshape: std::ptr::null(),
        holder: Value::NIL,
        value: Value::NIL,
    };
}
