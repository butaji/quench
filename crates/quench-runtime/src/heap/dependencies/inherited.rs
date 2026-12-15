//! The inherited field cache entries: a field load answered by a prototype above its receiver. An entry rests on its
//! fact (`FieldKey`, `vm::field_entries`), so it names no chain shapes; the entries live with the field tables.
use quench_edge::ShapeId;

use super::*;
use crate::Value;
use crate::heap::ProtoLink;

/// Prototypes an inherited field load may traverse to its holder, or to the end of the chain
/// for an absent name. Node's stream objects (an `IncomingMessage` above `Readable`, `Stream`,
/// `EventEmitter` and `Object.prototype`) sit five prototypes above their instances, and the
/// Babel parser's methods up to a dozen (its parser classes and plugin mixins); deeper chains
/// stay uncached.
pub const INHERITED_FIELD_CACHE_MAX_DEPTH: usize = 16;
/// A field load answered `depth` prototypes above a receiver of shape `receiver` and prototype link `prototype`.
/// `answer` says what the chain holds: a data slot with its holder, shape and value as read at the fill, or an
/// absent name answered `undefined`. The entry rests on its fact (`FieldKey`): the chain's layouts, and for a data
/// answer the holder shape's values. Its clear sets `receiver` to `NO_FIELD_RECEIVER`, and it then answers nothing.
#[derive(Clone)]
pub struct InheritedFieldCache {
    pub receiver: u32,
    /// The receiver's prototype link the entry was recorded for: a site keeps an entry per
    /// receiver shape and prototype, so instances of two classes that share a shape (Lua
    /// objects of one constructor under each class's metatable) keep an entry each.
    pub prototype: ProtoLink,
    pub atom: crate::bytecode::Atom,
    pub depth: u8,
    /// Whether a function may stand on the chain (`Vm::function_links_answer` of the name).
    pub function_links: bool,
    /// Whether a builtin receiver's own lookup of the entry's name is its shape's: the name is no
    /// private, virtual-field, index or canonical numeric name (`Vm::inherited_entry_answers`). An
    /// atom's class never changes, so it is decided once when the entry is recorded.
    pub builtin_answers: bool,
    pub answer: InheritedFieldAnswer,
    /// The layout id (`heap::layouts`) of a receiver the entry last answered, or `NO_INHERITED_LAYOUT`:
    /// its header word holds the receiver shape and the prototype link, so a receiver of that layout
    /// matches both on one compare.
    pub layout: u32,
    /// The prototype whose data slot answers, for a `Slot` answer.
    pub holder: Value,
    /// The answer: the holder's slot value read when the entry was recorded, or `undefined` for an absent name.
    pub constant: Value,
    /// The exact shape of the holder of a `Slot` answer: the holder shape of the entry's fact, and the dependency
    /// (`Dep::prototype`) an inherited hint's site rests on.
    pub constant_shape: ShapeId,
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
}
