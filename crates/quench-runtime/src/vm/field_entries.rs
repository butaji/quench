//! Property read cache entries: the field and accessor entries, and their site tables.

use quench_rows::SlotIndex;

use super::*;
use quench_edge::LayoutId;
use quench_edge::ShapeId;

#[derive(Clone, Copy, PartialEq, Eq)] // AUDIT(TOD-2541 #71c) open work order (do it, then delete this comment; never delete it unfixed): Measure this AoS against column-per-field, then split it into one column per field if the measurement wins.
pub struct FieldCache {
    pub receiver: u32,
    pub holder: u32,
    pub slot: SlotIndex,
    /// The layout id (`Object::layout_id`) of the object the entry was recorded with, where that
    /// object was at hand, else `NO_FIELD_HOLDER_LAYOUT`. For a holder read it is the holder's,
    /// naming its exact shape `holder` (`layouts::auxiliary`), so a read may guard the holder's
    /// whole header in one compare. For an own read it is the receiver's, naming its shape
    /// `receiver` and its storage form, which `NativeFieldLoad::formed` carries.
    pub(in crate::vm) holder_id: u32,
}

impl FieldCache {
    /// Decode the receiver at the boundary of the packed cache entry.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn receiver_shape(self) -> ShapeId {
        ShapeId::from_raw(self.receiver)
    }

    /// A formed lane hint stores the layout in place of the receiver shape.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn receiver_layout(self) -> LayoutId {
        LayoutId::from_raw(self.receiver)
    }

    /// An own read has no prototype holder.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn holder_shape(self) -> Option<ShapeId> {
        (self.holder != NO_FIELD_HOLDER).then(|| ShapeId::from_raw(self.holder))
    }

    /// The slot as the staged field reads take it, a `u16` word of the generated code's operand form. Every field
    /// cache slot fits one (`FIELD_CACHE_SLOT_CAPACITY`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn staged_slot(self) -> u16 {
        debug_assert!(self.slot.index() <= usize::from(u16::MAX));
        self.slot.word() as u16
    }

    /// The entry of an own data field at `slot` of receivers of exact shape `receiver`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn own(receiver: ShapeId, slot: SlotIndex) -> Self {
        Self {
            receiver: receiver.raw(),
            holder: NO_FIELD_HOLDER,
            slot,
            holder_id: NO_FIELD_HOLDER_LAYOUT,
        }
    }

    /// The entry of a data field at `slot` that `holder`, the immediate prototype of receivers of
    /// exact shape `receiver`, holds (`holder_id` its layout). The receiver's shape does not fix its
    /// prototype (every object without properties shares the empty shape, whatever its prototype):
    /// each hit reads `holder` through the receiver's live link and tests the holder's exact shape
    /// (`staged::entry::bound::holder_entry_value`, `Vm::ordinary_holder_entry_value`), and a hint
    /// formed from the entry keys by layout ids, which carry the link. Every holder entry is made here.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn holder_entry(
        receiver: ShapeId,
        holder: ShapeId,
        slot: SlotIndex,
        holder_id: LayoutId,
    ) -> Self {
        Self {
            receiver: receiver.raw(),
            holder: holder.raw(),
            slot,
            holder_id: holder_id.raw(),
        }
    }

    /// `self`, a holder entry, as a lane record's hint: its receiver and holder named by their
    /// layout ids (`Object::hint_layout`), which prove the storage form and the prototype link too.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn formed_holder(self, receiver: LayoutId, holder: LayoutId) -> Self {
        Self {
            receiver: receiver.raw(),
            holder: holder.raw(),
            holder_id: NO_FIELD_HOLDER_LAYOUT,
            ..self
        }
    }

    /// The entry of an own data field at `slot` of `receiver`, which keeps the receiver's layout
    /// id beside its shape. The layout is left out where the receiver is not of its exact shape
    /// (a dictionary or exotic receiver), since the id then names more than the entry's shape.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn own_formed(receiver: &Object, slot: SlotIndex) -> Self {
        let shape = receiver.shape();
        let holder_id = if receiver.exact_shape() == shape {
            receiver.layout_id().raw()
        } else {
            NO_FIELD_HOLDER_LAYOUT
        };
        Self {
            receiver: shape.raw(),
            holder: NO_FIELD_HOLDER,
            slot,
            holder_id,
        }
    }
}

pub const NO_FIELD_HOLDER: u32 = field_cache_layout::NO_HOLDER;

/// The holder layout id an entry holds where no holder object was at hand (`FieldCache::holder_id`).
pub(in crate::vm) const NO_FIELD_HOLDER_LAYOUT: u32 = field_cache_layout::NO_HOLDER_LAYOUT;

/// Where an accessor field cache's holder keeps its getter (`AccessorFieldCache::slot_accessor`):
/// in the slot itself (`ShapeAttributes::slot_getter`), as one of the slot's two endpoints
/// (`slot_accessor_pair`), or where its attributes say (the shape's accessor table).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::vm) enum SlotAccessor {
    Getter,
    Pair,
    Attributes,
}

/// A field site's read of an accessor of a shaped receiver, its own or on a prototype: it
/// holds while the receiver keeps its shape and prototype and the chain to `holder` keeps the
/// layout it was proved under, `holder`'s `slot` attributes carrying the getter.
#[derive(Clone, Copy)]
pub(in crate::vm) struct AccessorFieldCache {
    pub(in crate::vm) receiver: u32,
    /// The receiver's layout id (`Object::layout_id`): its shape and prototype in one word,
    /// which an ordinary receiver's hit compares instead of each.
    pub(in crate::vm) layout: LayoutId,
    /// The receiver's prototype, where the chain to `holder` starts.
    pub(in crate::vm) prototype: Value,
    /// The prototype holding the accessor, or `OWN_ACCESSOR` for the receiver itself, whose
    /// own slot each receiver of the shape fills with its own accessor.
    pub(in crate::vm) holder: Value,
    pub(in crate::vm) slot: SlotIndex,
    /// Where the holder's shape keeps the accessor at `slot` (`SlotAccessor`): the shape the
    /// entry proves (the receiver's for `OWN_ACCESSOR`, else the prototype holder's, which the
    /// cell covers) fixes it.
    pub(in crate::vm) slot_accessor: SlotAccessor,
    /// The fact the entry rests on (`OwnedFacts::rest`): the holder's values and the chain
    /// from `prototype` to `holder`. `None` for an own accessor, which rests on no prototype.
    pub(in crate::vm) fact: Option<FieldKey>,
    /// The site's next older entry in `Vm::accessor_fields`, or `NO_ACCESSOR_FIELD`.
    pub(in crate::vm) next: u32,
    /// The accessor function whose call `answer` stands for, or undefined: a read site's
    /// getter (`Vm::getter_entry_read`).
    /// The forward holds while the holder still holds this function: its body, and so what
    /// `answer` derived from it, is the function's own.
    pub(in crate::vm) getter: Value,
    /// What the call of `getter` on a receiver of the entry's layout does, without a call
    /// (getters-as-calls.md, trivial accessors).
    pub(in crate::vm) answer: AccessorForward,
}

impl AccessorFieldCache {
    /// Whether this entry rests on `key`.
    pub(in crate::vm) fn rests_on(&self, key: FieldKey) -> bool {
        self.fact == Some(key)
    }

    /// Empties the entry once its fact retired: no receiver's layout is `NO_FIELD_RECEIVER`, so it answers nothing.
    pub(in crate::vm) fn forget(&mut self) {
        self.receiver = NO_FIELD_RECEIVER;
        self.layout = LayoutId::from_raw(NO_FIELD_RECEIVER);
        self.fact = None;
    }
}

/// What an accessor entry's function does for a receiver of its layout
/// (`AccessorFieldCache::answer`), recognized once from its body: a field read at a
/// fixed slot, a constant, or the receiver itself. `None` is no forward: the call runs.
#[derive(Clone, Copy)]
pub enum AccessorForward {
    None,
    /// `return this.f` or `return this.#f`: that read's field entry, which proves the
    /// receiver's shape itself (an own or holder entry of a public name; a private name's
    /// own slot under the getter's home).
    Field(FieldCache),
    /// `return k` of a primitive `k` that is no heap value.
    Constant(Value),
    /// `return this` of a function with its own `this` binding.
    Receiver,
}

/// A cache site without an accessor entry (`Vm::accessor_field_indices`).
pub(in crate::vm) const NO_ACCESSOR_FIELD: u32 = object::MRU_CHAIN_END;

/// The fact a field entry rests on: the values of `holder_shape` (`NO_FIELD_RECEIVER` for an add, which proves the
/// layouts of its chain alone), and the chain of `depth` prototypes from the receiver prototype `link`. Its dependent
/// (`Vm::field_fact_dependent`) retires when any of them changes, and then empties the entries resting on it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::vm) struct FieldKey {
    /// The holder shape whose values the fact holds; `None` for an add's chain alone.
    holder_shape: Option<ShapeId>,
    link: ProtoLink,
    depth: u8,
}

impl FieldKey {
    /// The fact of an add's prototype chain of `depth` shapes from `link`.
    pub(in crate::vm) fn chain(link: ProtoLink, depth: u8) -> Self {
        Self { holder_shape: None, link, depth }
    }

    /// The fact of an accessor on a holder of `holder_shape`, `depth` prototypes above a receiver whose prototype is `link`.
    pub(in crate::vm) fn holder(holder_shape: ShapeId, link: ProtoLink, depth: u8) -> Self {
        Self { holder_shape: Some(holder_shape), link, depth }
    }

    /// The holder shape whose values the fact holds, if it has one.
    pub(in crate::vm) fn holder_shape(self) -> Option<ShapeId> {
        self.holder_shape
    }

    /// The prototype link the fact's chain starts from.
    pub(in crate::vm) fn link(self) -> ProtoLink {
        self.link
    }

    /// The number of prototypes the fact's chain covers.
    pub(in crate::vm) fn depth(self) -> u8 {
        self.depth
    }
}

/// What a field entry rests on, by where it sits: an add set (by index), a keyed add (by index), an accessor entry
/// or an inherited entry (by index). Entries move within their tables, so a record names a place and the entry there is
/// checked against the key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::vm) enum FieldRest {
    Add(usize),
    Keyed(usize),
    Accessor(usize),
    Inherited(usize),
}

impl InheritedFieldCache {
    /// The fact the entry rests on: the chain of `depth` prototypes from `prototype`, and for a data answer the
    /// holder shape's values as well.
    pub(in crate::vm) fn fact(&self) -> FieldKey {
        match self.answer.holder_shape() {
            Some(shape) => FieldKey::holder(shape, self.prototype, self.depth),
            None => FieldKey::chain(self.prototype, self.depth),
        }
    }

    /// Whether this entry answers and rests on `key`.
    pub(in crate::vm) fn rests_on(&self, key: FieldKey) -> bool {
        self.receiver != NO_FIELD_RECEIVER && self.fact() == key
    }

    /// Empties the entry once its fact retired: no receiver's shape is `NO_FIELD_RECEIVER`, so it answers nothing.
    pub(in crate::vm) fn forget(&mut self) {
        self.receiver = NO_FIELD_RECEIVER;
    }
}

/// The field tables a fact's dependent empties entries of. Behind one cell (`FieldSites::tables`), so the dependent holds
/// it weakly and its clear reaches the entries without the site table.
pub(in crate::vm) struct FieldFactTables {
    pub(in crate::vm) add_sets: Vec<FieldAddCacheSet>,
    /// The add sets no site names any more (`release_add_set`), which `new_add_set` hands out again.
    free_add_sets: Vec<u32>,
    /// Keyed adds, direct-mapped by source shape and atom (`shape_key_index`).
    pub(in crate::vm) keyed_adds: lazy_table::LazyEntries<FieldAddCache, KEYED_ADD_ENTRIES>,
    /// Accessor reads, each site's chain linked newest first through `next` (`FieldSites::accessor_indices`).
    pub(in crate::vm) accessors: Vec<AccessorFieldCache>,
    /// Inherited reads, each site's chain linked newest first through `next` (`FieldSites::inherited_indices`).
    pub(in crate::vm) inherited: Vec<InheritedFieldCache>,
    /// The accessor and inherited entries no site's chain names any more (`release_accessor_chain`,
    /// `release_inherited_chain`), which the next record reuses.
    pub(in crate::vm) free_accessors: Vec<u32>,
    pub(in crate::vm) free_inherited: Vec<u32>,
}

impl FieldFactTables {
    pub(in crate::vm) fn new() -> Self {
        Self {
            add_sets: Vec::new(),
            free_add_sets: Vec::new(),
            keyed_adds: Default::default(),
            accessors: Vec::new(),
            inherited: Vec::new(),
            free_accessors: Vec::new(),
            free_inherited: Vec::new(),
        }
    }

    /// An empty add set's index: a released one, else a new one.
    pub(in crate::vm) fn new_add_set(&mut self) -> usize {
        if let Some(set) = self.free_add_sets.pop() {
            return set as usize;
        }
        self.add_sets.push(FieldAddCacheSet::EMPTY);
        self.add_sets.len() - 1
    }

    /// Empties the add set `set` a site stopped naming and keeps it for `new_add_set`: the site's
    /// index is the set's one owner, so a set outlives no site.
    pub(in crate::vm) fn release_add_set(&mut self, set: u32) {
        if let Some(entry) = self.add_sets.get_mut(set as usize) {
            *entry = FieldAddCacheSet::EMPTY;
            self.free_add_sets.push(set);
        }
    }

    /// Empties the entries resting on `key` at the `places` named for it (the dependent of `key` retired, and took
    /// them from `OwnedFacts`): each place is visited once, and the entries there that rest on `key` are emptied.
    pub(in crate::vm) fn forget_resting_on(&mut self, key: FieldKey, places: &[FieldRest]) {
        for &rest in places {
            self.forget_rest_on(rest, key);
        }
    }

    /// Empties the entry at `rest` if it rests on `key`.
    fn forget_rest_on(&mut self, rest: FieldRest, key: FieldKey) {
        match rest {
            FieldRest::Add(set) => {
                if let Some(set) = self.add_sets.get_mut(set) {
                    set.forget_resting_on(key);
                }
            }
            FieldRest::Keyed(index) => {
                if self.keyed_adds[index].rests_on(key) {
                    self.keyed_adds[index] = FieldAddCache::EMPTY;
                }
            }
            FieldRest::Accessor(index) => {
                if let Some(entry) = self.accessors.get_mut(index) && entry.rests_on(key) {
                    entry.forget();
                }
            }
            FieldRest::Inherited(index) => {
                if let Some(entry) = self.inherited.get_mut(index) && entry.rests_on(key) {
                    entry.forget();
                }
            }
        }
    }
}

/// Receiver shapes one site's inherited entries remember: a method inherited from beyond the
/// immediate prototype read on instances of several subclasses (DeltaBlue's constraints)
/// reaches one site with a shape per class. A further shape reuses the oldest entry.
pub(in crate::vm) const INHERITED_FIELD_CACHE_WAYS: usize = 4;

// Reusing the oldest entry unlinks it from an older-than-head predecessor.
const _: () = assert!(INHERITED_FIELD_CACHE_WAYS > 1);

/// Receiver shapes one site's accessor entries remember (`Vm::record_accessor_entry`). A
/// getter on a prototype is read from instances that differ by which fields their factory
/// set, as Air's `Arg` kinds do (about ten shapes reading `isStack`); a site past its ways
/// leaves the lane at each miss and evicts an entry another shape needs next.
pub(in crate::vm) const ACCESSOR_FIELD_CACHE_WAYS: usize = 16;

pub const NO_FIELD_RECEIVER: u32 = field_cache_layout::NO_RECEIVER;

/// A cache site without an inherited entry (`Vm::inherited_field_indices`).
pub(in crate::vm) const NO_INHERITED_FIELD: u32 = object::MRU_CHAIN_END;

// A cached add proves every prototype up to this depth. Node's stream objects (an
// `IncomingMessage` above `Readable`, `Stream`, `EventEmitter` and `Object.prototype`) add
// their fields five prototypes below the chain's end; deeper chains stay uncached. Every
// entry carries this many shapes, and recorded adds proved at most four (V8-v7, npm
// TypeScript and ESLint census, `field_add_cache_depth_counts`, 2026-10-23), so eight keeps
// the streams' five with room and halves the sixteen an inherited read keeps.
pub(in crate::vm) const FIELD_ADD_CACHE_MAX_PROTO_DEPTH: usize = 8;

/// Bits of a keyed add's index into `FieldFactTables::keyed_adds`.
pub(in crate::vm) const KEYED_ADD_INDEX_BITS: u32 = 8;

/// Keyed adds the VM remembers, direct-mapped by source shape and key: express's JSON body
/// path makes fifteen a request into header and parameter objects, whose shapes repeat.
pub(in crate::vm) const KEYED_ADD_ENTRIES: usize = 1 << KEYED_ADD_INDEX_BITS;

/// Source shapes one add site remembers; the oldest is evicted beyond this. Objects whose
/// optional fields are assigned in varying order reach one add site with several shapes.
pub(in crate::vm) const FIELD_ADD_CACHE_WAYS: usize = 4;

/// The empty entry (`field_cache_layout::EMPTY`), which a fresh cache site holds.
pub(in crate::vm) const EMPTY_CACHE: FieldCache = FieldCache {
    receiver: field_cache_layout::EMPTY.receiver,
    holder: field_cache_layout::EMPTY.holder,
    slot: SlotIndex::from_word(field_cache_layout::EMPTY.slot),
    holder_id: field_cache_layout::EMPTY.holder_id,
};

/// Stored as its `FieldCacheWords`, which complement the entry against `EMPTY`, so the empty entry is zero words.
impl site_table::SiteEntry for FieldCache {
    type Stored = FieldCacheWords;
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn store(self) -> FieldCacheWords {
        FieldCacheWords::encode(
            self.receiver,
            self.holder,
            self.slot.word(),
            self.holder_id,
        )
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn load(stored: FieldCacheWords) -> Self {
        let (receiver, holder, slot, holder_id) = stored.decode();
        Self {
            receiver,
            holder,
            // The upper bytes of the slot word hold the site's leaves count, which a loaded entry must not carry.
            slot: SlotIndex::from_word(slot & field_cache_layout::SLOT_MASK),
            holder_id,
        }
    }
}

// SAFETY: four `u32` words, with no padding, and every bit pattern valid.
unsafe impl site_table::StoredWords for FieldCacheWords {}

#[cfg(test)]
mod encoding_tests {
    use super::*;
    use super::site_table::SiteEntry;

    #[test]
    fn own_and_inherited_shapes_survive_site_storage() {
        let shape = ShapeId::from_raw(17);
        let own = FieldCache::own(shape, SlotIndex::from_word(u32::from(u16::MAX)));
        let loaded = FieldCache::load(own.store());
        assert_eq!(loaded.receiver_shape(), shape);
        assert_eq!(loaded.holder_shape(), None);
        assert_eq!(loaded.staged_slot(), u16::MAX);

        let inherited = FieldCache { holder: 0, holder_id: 23, ..own };
        let loaded = FieldCache::load(inherited.store());
        assert_eq!(loaded.holder_shape(), Some(ShapeId::from_raw(0)));
        assert_eq!(loaded.holder_id, 23);
    }

    #[test]
    fn formed_hint_preserves_the_whole_layout_id() {
        let layout = LayoutId::from_raw(91);
        let hint = FieldCache { receiver: layout.raw(), ..EMPTY_CACHE };
        assert_eq!(FieldCache::load(hint.store()).receiver_layout(), layout);
    }
}
