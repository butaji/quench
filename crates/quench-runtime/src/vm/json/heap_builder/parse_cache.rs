//! What JSON parses learn and reuse: the layouts their objects took, and their keys' atoms and strings.

use quench_rows::ShapeId;

use super::*;
use quench_edge::ShapeId;

#[derive(Default)]
pub(crate) struct JsonParseCache(pub(super) Option<Box<JsonParseState>>);

/// What JSON parses learn and later parses reuse: the layouts their objects took, their keys'
/// atoms and their strings, as V8 keeps a JSON key list's map transitions. A collection
/// renumbers shapes and frees the values, so these hold only within one collection epoch of
/// one realm; atoms outlive collections, so `ascii_keys` stays.
#[derive(Default)]
pub(in crate::vm::json) struct JsonParseState {
    /// The collection epoch and object prototype the layouts and strings belong to.
    pub(super) owner: Option<(u64, Value)>,
    /// The layouts parses met, `JSON_EMPTY_LAYOUT` first, and the keys added to them.
    pub(super) layouts: Vec<JsonLayout>,
    pub(super) edges: Vec<JsonLayoutEdge>,
    /// The first edge the latest object of each context took: objects that are the value
    /// of one member, directly or within arrays, mostly share a layout, as V8's parse expects
    /// of an array's elements. The context of an object under a member is one past the
    /// edge of that member's key; `JSON_ROOT_CONTEXT` precedes them.
    pub(super) first_keys: Vec<u32>,
    /// The edge of each (layout, key) add, for a key other than the one expected.
    pub(super) edge_index: rustc_hash::FxHashMap<(u32, Atom), u32>,
    /// The ASCII text of each edge's key.
    pub(super) key_bytes: Vec<u8>,
    /// The atom of each ASCII key parses met outside the expected edges: a JSON text
    /// repeats a few keys, which this hashes a word at a time instead of interning unit by
    /// unit (`intern_unit_run_atom`). Atoms outlive every collection.
    pub(super) ascii_keys: rustc_hash::FxHashMap<Box<[u8]>, Atom>,
    /// The string value made of each ASCII run of the text parses met, with the run's
    /// bytes in `string_bytes`: a string has no identity, so a run the text repeats takes
    /// the value made once, as V8 internalizes a JSON text's repeated strings. The table
    /// holds copies of the distinct runs, so the builder borrows nothing of the text.
    pub(super) strings: hashbrown::HashTable<(Range<u32>, Value)>,
    pub(super) string_bytes: Vec<u8>,
    /// The stacks each parse gathers members on, empty between parses: their storage stays
    /// for the next parse (`JsonBuilder::stacks`).
    pub(super) stacks: JsonStacks<Value, Atom, JsonObjectLayout>,
}

/// Bytes of keys and strings past which the cache is dropped rather than kept: a large text
/// (a data literal) would otherwise stay resident through its strings.
pub(in crate::vm::json) const JSON_CACHE_BYTES: usize = 1 << 16;
/// Bytes of key and string text one layout edge may stand for: the edges a cache keeps are
/// bounded by the cache's byte budget divided by this.
pub(in crate::vm::json) const JSON_CACHE_BYTES_PER_EDGE: usize = 16;
/// Distinct keys past which the atom table is cleared at the end of a parse, so texts with
/// ever-new keys do not grow it without bound. Atoms are re-interned on their next use.
pub(in crate::vm::json) const JSON_CACHE_KEYS: usize = 1 << 12;
/// Bytes of distinct string runs the string table keeps. Past it a new run is made fresh and
/// not recorded, so a text of many distinct strings (UUIDs, ids) neither grows the table nor
/// drops the layouts the same parse learned; repeated runs seen before the bound still share.
pub(in crate::vm::json) const JSON_CACHE_STRING_BYTES: usize = 1 << 18;

impl JsonParseState {
    /// Readies this cache for a parse in `epoch` of the realm of `object_prototype`, whose
    /// empty object takes `empty_shape()`: emptied of other epochs' layouts and strings.
    #[inline(always)]
    pub(super) fn prepare(
        &mut self,
        epoch: u64,
        object_prototype: Value,
        empty_shape: impl FnOnce() -> u32,
    ) {
        if self.owner != Some((epoch, object_prototype)) {
            self.renew(epoch, object_prototype, empty_shape());
        }
    }

    /// `prepare` of a cache another epoch or realm filled.
    #[cold]
    pub(super) fn renew(&mut self, epoch: u64, object_prototype: Value, empty_shape: ShapeId) {
        self.owner = Some((epoch, object_prototype));
        self.layouts.clear();
        self.layouts.push(JsonLayout {
            shape: empty_shape,
            expected: JSON_UNPLANNED,
        });
        self.edges.clear();
        self.first_keys.clear();
        self.first_keys.push(JSON_UNPLANNED);
        self.edge_index.clear();
        self.key_bytes.clear();
        self.strings.clear();
        self.string_bytes.clear();
    }

    /// Clears the atom table once it holds more keys than `JSON_CACHE_KEYS`, which keeps the
    /// table from growing with every distinct key of every text parsed.
    pub(super) fn trim_keys(&mut self) {
        if self.ascii_keys.len() > JSON_CACHE_KEYS {
            self.ascii_keys.clear();
        }
    }

    /// Whether the cache is within its key and edge budgets, so the next parse keeps it. The
    /// string table is bounded on insert (`JSON_CACHE_STRING_BYTES`), so it does not decide.
    pub(super) fn small(&self) -> bool {
        self.key_bytes.len() <= JSON_CACHE_BYTES
            && self.edges.len() <= JSON_CACHE_BYTES / JSON_CACHE_BYTES_PER_EDGE
    }
}
