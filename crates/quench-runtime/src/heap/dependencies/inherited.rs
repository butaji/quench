//! The inherited field caches: a field load answered by a prototype above its receiver, and the
//! interned prototype-shape chains they name (`Dependencies::push_inherited`).
use super::*;
use crate::heap::ProtoLink;
use quench_edge::{ShapeId, LayoutId};

/// Prototypes an inherited field load may traverse to its holder, or to the end of the chain
/// for an absent name. Node's stream objects (an `IncomingMessage` above `Readable`, `Stream`,
/// `EventEmitter` and `Object.prototype`) sit five prototypes above their instances, and the
/// Babel parser's methods up to a dozen (its parser classes and plugin mixins); deeper chains
/// stay uncached.
pub const INHERITED_FIELD_CACHE_MAX_DEPTH: usize = 16;
/// A field load answered `depth` prototypes above a receiver of shape `receiver`: the chain
/// still has exactly the `depth` prototype shapes interned at `chain`
/// (`Dependencies::inherited_chain`), and `answer` says what that chain holds.
///
/// The shapes are interned, not held inline: every site reading through one class
/// hierarchy names the same chain, and an inline array of `INHERITED_FIELD_CACHE_MAX_DEPTH`
/// shapes was 64 of the entry's 120 bytes. An entry is now 64: holder, constant and watch
/// (24), receiver, prototype, atom, chain, proved prototype, proved layout and next (28), answer
/// (4), depth, function links, builtin answers and proved (4), and padding.
#[derive(Clone)]
pub struct InheritedFieldCache {
    pub receiver: u32,
    /// The receiver's prototype link the entry was recorded for: a site keeps an entry per
    /// receiver shape and prototype, so instances of two classes that share a shape (Lua
    /// objects of one constructor under each class's metatable) keep a proof each.
    pub prototype: ProtoLink,
    pub atom: crate::bytecode::Atom,
    /// Where the chain's prototype shapes start in the interned chains
    /// (`Dependencies::intern_inherited_chain`).
    pub chain: u32,
    pub depth: u8,
    /// Whether a function may stand on the chain (`Vm::function_links_answer` of the name).
    pub function_links: bool,
    /// Whether a builtin receiver's own lookup of the entry's name is its shape's: the name is no
    /// private, virtual-field, index or canonical numeric name (`Vm::inherited_entry_answers`). An
    /// atom's class never changes, so it is decided once when the entry is recorded.
    pub builtin_answers: bool,
    pub answer: InheritedFieldAnswer,
    /// Whether a walk proved the chain from `proved_prototype` up to `proved_holder`, its
    /// last recorded prototype: the table clears it when any prototype the walk read
    /// changes or dies (`Dependencies::prove_inherited`), so it never outlives the record
    /// it names, and a use needs no walk while it holds.
    pub proved: bool,
    /// The receiver's prototype link the proof holds for, compared undecoded.
    pub proved_prototype: ProtoLink,
    /// The layout id (`heap::layouts`) of a receiver the proof last answered, or
    /// `NO_PROVED_LAYOUT`: its header word holds the receiver shape and the prototype link,
    /// so a receiver of that layout matches both on one compare. Reset with each new proof.
    pub proved_layout: LayoutId,
    pub proved_holder: Value,
    /// The value a `Slot` answer read under the current proof, held while `constant_watch`
    /// is published (`heap::watch_prototype_values` of the holder): a use then reads it
    /// without the holder. `None` before a read and once a walk proves the chain again.
    pub constant: Value,
    pub constant_watch: Option<crate::heap::PrototypeValueWatch>,
    /// The site's next older entry, or `NO_INHERITED_FIELD`: a site keeps up to
    /// `INHERITED_FIELD_CACHE_WAYS` receiver shapes, newest first.
    pub next: u32,
}
/// Shape chains interned once each, by content: a cache entry names its chain by the
/// offset of its first shape, and keeps its length itself. Stored as each chain's length,
/// then its shapes, with a hash table of the offsets. Equal chains intern to one offset, so
/// two entries' chains are equal exactly when their offsets and lengths are.
#[derive(Default)]
pub(crate) struct InternedChains {
    words: Vec<u32>,
    index: hashbrown::HashTable<u32>,
}

impl InternedChains {
    fn at(words: &[u32], offset: u32) -> &[u32] {
        let offset = offset as usize;
        let len = words[offset - 1] as usize;
        &words[offset..offset + len]
    }

    /// The hash of a chain's shape words, as `[u32]` hashes them: its length, then each word.
    fn hash(words: impl ExactSizeIterator<Item = u32>) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        words.len().hash(&mut hasher);
        for word in words {
            word.hash(&mut hasher);
        }
        hasher.finish()
    }

    /// The offset of `shapes`, interned first where no chain held them yet; an empty chain
    /// names offset zero and holds nothing.
    pub(crate) fn intern(&mut self, shapes: &[ShapeId]) -> u32 {
        if shapes.is_empty() {
            return 0;
        }
        let hash = Self::hash(shapes.iter().map(|shape| shape.raw()));
        let words = &self.words;
        if let Some(&offset) = self.index.find(hash, |&offset| {
            Self::at(words, offset).iter().copied().eq(shapes.iter().map(|shape| shape.raw()))
        }) {
            return offset;
        }
        self.words.push(shapes.len() as u32);
        let offset = u32::try_from(self.words.len()).expect("interned chains fit u32");
        self.words.extend(shapes.iter().map(|shape| shape.raw()));
        let words = &self.words;
        self.index.insert_unique(hash, offset, |&offset| {
            Self::hash(Self::at(words, offset).iter().copied())
        });
        offset
    }

    /// The `len` shape words interned at `offset` (`ShapeId::raw`); empty for an offset no
    /// chain of that length starts at.
    #[inline(always)]
    pub(crate) fn get(&self, offset: u32, len: usize) -> &[u32] {
        self.words
            .get(offset as usize..)
            .and_then(|chain| chain.get(..len))
            .unwrap_or(&[])
    }

    /// Drops every chain: no entry names one any more.
    pub(crate) fn clear(&mut self) {
        self.words.clear();
        self.index.clear();
    }
}

impl Dependencies {
    /// Inherited field cache entry `entry`.
    ///
    /// # Safety
    /// `entry` is an index `push_inherited` returned since the last `clear_inherited`.
    #[inline(always)]
    pub(crate) unsafe fn inherited_unchecked(&self, entry: u32) -> &InheritedFieldCache {
        // SAFETY: as the caller promises.
        unsafe { self.table().inherited.get_unchecked(entry as usize) }
    }

    #[inline(always)]
    pub(crate) fn inherited(&self, entry: u32) -> &InheritedFieldCache {
        &self.table().inherited[entry as usize]
    }

    /// Inherited field cache entry `entry`, where the cache holds one.
    #[inline(always)]
    pub(crate) fn inherited_get(&self, entry: u32) -> Option<&InheritedFieldCache> {
        self.table().inherited.get(entry as usize)
    }

    pub(crate) fn inherited_mut(&mut self, entry: u32) -> &mut InheritedFieldCache {
        &mut self.table_mut().inherited[entry as usize]
    }

    /// How many inherited entries the cache holds.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn inherited_count(&self) -> usize {
        self.table().inherited.len()
    }

    /// The offset of `shapes` among the interned chains, interned first where no entry named
    /// it yet; an empty chain names none. Chains repeat across sites and receiver shapes
    /// (one class hierarchy's), so the table grows by the distinct chains only, however
    /// often a site records.
    pub(crate) fn intern_inherited_chain(&mut self, shapes: &[ShapeId]) -> u32 {
        self.table_mut().inherited_chains.intern(shapes)
    }

    /// The prototype shapes `cache`'s chain names, nearest first.
    #[inline(always)]
    pub(crate) fn inherited_chain(&self, cache: &InheritedFieldCache) -> &[u32] {
        self.table()
            .inherited_chains
            .get(cache.chain, usize::from(cache.depth))
    }

    /// Adds `cache` as a new inherited entry, and its index.
    pub(crate) fn push_inherited(&mut self, cache: InheritedFieldCache) -> u32 {
        let entry = self.table().inherited.len() as u32;
        let reader = table_reader(&self.0, Holds::Inherited(entry));
        let table = self.table_mut();
        table.inherited.push(cache);
        table.inherited_readers.push(reader);
        entry
    }

    /// Holds inherited field cache entry `entry`'s chain proof, as read from `subjects`: a change to any of them
    /// clears it. Unheld where the readers memo has no room.
    pub(crate) fn prove_inherited(&mut self, entry: u32, subjects: &[u32]) {
        let table = self.table_mut();
        let reader = Rc::clone(&table.inherited_readers[entry as usize]);
        if subjects
            .iter()
            .all(|subject| deps::subscribe(space::LAYOUT, *subject, &reader))
        {
            table.inherited[entry as usize].proved = true;
        }
    }

    /// Holds fact-table entry `entry` of `store` as read from `subjects`: a change to any of them clears it
    /// (`Holds::Fact`). An entry the readers memo cannot hold is cleared at once.
    pub(crate) fn prove_fact(&self, store: FactStore, entry: u32, subjects: &[u32]) {
        // SAFETY: as `table`: no reference to the table is live across this call.
        let table = unsafe { &mut *self.0.get() };
        table.fact_store = Some(store);
        let reader = reader_at(&mut table.fact_readers, entry as usize, || {
            table_reader(&self.0, Holds::Fact(entry))
        });
        if !subjects
            .iter()
            .all(|subject| deps::subscribe(space::LAYOUT, *subject, &reader))
        {
            store.clear(entry);
        }
    }

    /// Drops every inherited entry's proof: the caches were cleared.
    pub(crate) fn clear_inherited(&mut self) {
        let table = self.table_mut();
        table.inherited.clear();
        table.inherited_readers.clear();
        table.inherited_chains.clear();
    }
}
