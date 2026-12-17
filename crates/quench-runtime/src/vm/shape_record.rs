//! Shape records: the shape tree, its facts, its lookup index and its memo.


use super::*;
use quench_edge::ShapeId;
use quench_rows::SlotIndex;

pub(in crate::vm) struct ShapeLookupIndex {
    /// The shape's properties in definition order with their slots; deleted ones are `VACANT_SLOT`.
    pub(in crate::vm) entries: Vec<(property_key::PropertyKey, u32)>,
    /// Positions in `entries`, hashed by key: the pairs themselves are stored once.
    pub(in crate::vm) positions: hashbrown::HashTable<u32>,
    /// Stored attributes by slot; a slot past the end, or `None`, keeps the default.
    pub(in crate::vm) attributes: Vec<Option<ShapeAttributes>>,
    /// An owned dictionary's deletes and descriptor edits that made a shape (`owned_dictionary_edit`).
    pub(in crate::vm) edits: u8,
}

impl ShapeLookupIndex {
    pub(in crate::vm) fn key_hash(key: property_key::PropertyKey) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        key.hash(&mut hasher);
        hasher.finish()
    }
    /// Publish the same ordered entry for a layout built in bulk or extended
    /// by one property. A hole in storage consumes no position in a fresh index.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn append_entry(
        &mut self,
        key: property_key::PropertyKey,
        slot: SlotIndex,
        attributes: ShapeAttributes,
    ) {
        let position = self.entries.len();
        self.entries.push((key, slot.word()));
        self.index_entry(position);
        self.record_attributes(slot, attributes);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn index_entry(&mut self, position: usize) {
        let entries = &self.entries;
        let hash = Self::key_hash(entries[position].0);
        let position = u32::try_from(position).expect("shape width fits u32");
        self.positions.insert_unique(hash, position, |&position| {
            Self::key_hash(entries[position as usize].0)
        });
    }

    /// The index of a child shape, from its parent's index and the transition between
    /// them, as `derive_shape_lookup_index` would build it.
    pub(in crate::vm) fn extended_by(
        mut self: Box<Self>,
        transition: ShapeTransition,
    ) -> Option<Box<Self>> {
        match transition {
            ShapeTransition::Add {
                key,
                slot,
                attributes,
            } => {
                debug_assert!(self.slot(key).is_none(), "a shape adds only absent keys");
                self.append_entry(key, slot, attributes.shape());
            }
            ShapeTransition::Descriptor { slot, attributes } => {
                self.record_attributes(slot, attributes);
            }
            ShapeTransition::Delete { key, slot } => self.remove(key, slot)?,
            ShapeTransition::FunctionName { .. }
            | ShapeTransition::FunctionNameReconfigured
            | ShapeTransition::FunctionLengthReconfigured
            | ShapeTransition::Constructed { .. }
            | ShapeTransition::Root
            | ShapeTransition::Vacant
            | ShapeTransition::Dictionary { .. } => {}
        }
        Some(self)
    }
    /// The slot's newest attributes; default ones are not stored.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn record_attributes(&mut self, slot: SlotIndex, attributes: ShapeAttributes) {
        if attributes != DEFAULT_SHAPE_ATTRIBUTES {
            crate::dense_map::write_at(&mut self.attributes, slot.index(), Some(attributes));
        } else if let Some(entry) = self.attributes.get_mut(slot.index()) {
            *entry = None;
        }
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn entry_position(&self, key: property_key::PropertyKey) -> Option<usize> {
        self.positions
            .find(Self::key_hash(key), |&position| {
                self.entries[position as usize].0 == key
            })
            .map(|&position| position as usize)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn slot(&self, key: property_key::PropertyKey) -> Option<u32> {
        self.entry_position(key)
            .map(|position| self.entries[position].1)
    }
}

/// Facts a shape inherits from its chain: once a transition introduces one, every descendant
/// keeps it. Two bytes, so `Shape` keeps its size; bits 10 and 11 hold the shape's child count
/// (`CHILDREN_MASK`, not inherited), and the top three bits its dictionary trigger
/// (`DICTIONARY_MASK`).
#[quench_macros::test_visible]
#[derive(Clone, Copy, Default)]
pub(in crate::vm) struct ShapeFacts(pub(in crate::vm) u16);

impl ShapeFacts {
    /// A symbol key or a table accessor of the chain may be a GC root.
    pub(in crate::vm) const MAY_HAVE_GC_ROOTS: u16 = 1 << 0;
    /// Some property of the chain was a `SLOT_GETTER` accessor, so a raw slot read must check
    /// whether the slot holds a getter rather than a value. A pair cell's slot is told by its
    /// value instead (`Vm::is_accessor_pair`), under `ACCESSOR_PAIRS`, so a shape of data
    /// properties and pairs, as a logger object with a `level` pair, keeps reading raw.
    pub(in crate::vm) const SLOT_GETTERS: u16 = 1 << 1;
    /// Some property of the chain was made an accessor. Only a descriptor transition makes
    /// one, as an add carries data attributes, so a chain without this fact holds data
    /// properties alone and a read of any slot is its value.
    pub(in crate::vm) const ACCESSORS: u16 = 1 << 2;
    /// Some property of the chain was made an accessor with a setter, as every lazy data
    /// property is, rather than a getter alone: its functions in `Vm::shape_accessors`
    /// (`ShapeAttributes::table_accessors`) or a pair cell in its slot (`slot_accessor_pair`).
    pub(in crate::vm) const ACCESSOR_PAIRS: u16 = 1 << 3;
    /// Some property of the chain was deleted, or left a vacant slot when it was rebuilt: a
    /// deletion past `SHARED_DELETIONS` makes the object its own dictionary (`DictionaryTrigger::DeletionPattern`).
    pub(in crate::vm) const DELETIONS: u16 = 1 << 4;
    /// A transition introduced non-default slot attributes. Without this fact every
    /// allocated slot has the default data descriptor, including vacated slots.
    pub(in crate::vm) const NON_DEFAULT_ATTRIBUTES: u16 = 1 << 5;
    /// The chain recorded a function's original name (`ShapeTransition::FunctionName`): its own
    /// `name` and `length`, where it still has them, are the creation-time properties unless
    /// one of the two facts below says a redefinition changed it.
    pub(in crate::vm) const FUNCTION_NAMED: u16 = 1 << 6;
    /// The function's own `name` was redefined (`ShapeTransition::FunctionNameReconfigured`).
    pub(in crate::vm) const NAME_RECONFIGURED: u16 = 1 << 7;
    /// The function's own `length` was redefined (`ShapeTransition::FunctionLengthReconfigured`).
    pub(in crate::vm) const LENGTH_RECONFIGURED: u16 = 1 << 8;
    /// A transition added a property under a non-string key: a symbol or a private name (any
    /// `PropertyKey` but `String`). Read by `Vm::shape_may_have_symbol_keys`.
    pub(in crate::vm) const HAS_SYMBOL_KEY: u16 = 1 << 9;
    /// The chain added a metatable slot (`meta_hooks::METATABLE_HOME`): the object's metatable
    /// is a fact of its layout. Bit 12, between the child count and the dictionary trigger.
    pub(in crate::vm) const METATABLE: u16 = 1 << 12;

    /// Match the transition once. Only a new property can introduce a
    /// non-string key, and only a descriptor can name table accessors.
    pub(in crate::vm) fn extended_by(self, transition: ShapeTransition) -> Self {
        use ShapeTransition::*;
        let added = match transition {
            Add { key, attributes, .. } => attributes.facts().0 | Self::key_facts(key),
            Descriptor { attributes, .. } => Self::of_attributes(attributes).0,
            Delete { .. } | Vacant => Self::DELETIONS,
            FunctionName { .. } => Self::FUNCTION_NAMED,
            FunctionNameReconfigured => Self::NAME_RECONFIGURED,
            FunctionLengthReconfigured => Self::LENGTH_RECONFIGURED,
            Root | Constructed { .. } | Dictionary { .. } => 0,
        };
        Self(self.0 | added)
    }

    fn key_facts(key: property_key::PropertyKey) -> u16 {
        use property_key::PropertyKey;
        match key {
            PropertyKey::String(_) => 0,
            PropertyKey::Symbol(_) => Self::MAY_HAVE_GC_ROOTS | Self::HAS_SYMBOL_KEY,
            PropertyKey::Private(home, _) => {
                Self::MAY_HAVE_GC_ROOTS | Self::HAS_SYMBOL_KEY
                    | introduced(home.to_bits() == super::meta_hooks::METATABLE_HOME.to_bits(), Self::METATABLE)
            }
        }
    }

    /// The same descriptor laws serve arbitrary edits and the finite add table.
    pub(in crate::vm) const fn of_attributes(attributes: ShapeAttributes) -> Self {
        let table = attributes.table_accessors();
        Self(
            introduced(table, Self::MAY_HAVE_GC_ROOTS)
                | introduced(!matches!(attributes, DEFAULT_SHAPE_ATTRIBUTES), Self::NON_DEFAULT_ATTRIBUTES)
                | introduced(attributes.slot_getter(), Self::SLOT_GETTERS)
                | introduced(attributes.accessor, Self::ACCESSORS)
                | introduced(table || attributes.slot_accessor_pair(), Self::ACCESSOR_PAIRS),
        )
    }

    /// The cached child count, in bits 10 and 11: none, exactly one, or `CHILDREN_MANY` for two or more,
    /// which saturates. Set by `ShapeTransitionIndex::insert`, never
    /// inherited: `Shape::child` clears the bits `extended_by` copies from the parent.
    pub(in crate::vm) const CHILDREN_SHIFT: u32 = 10;
    pub(in crate::vm) const CHILDREN_MASK: u16 = 0b11 << Self::CHILDREN_SHIFT;
    pub(in crate::vm) const CHILDREN_MANY: u16 = 2;

    /// The number of shared transitions: 0, 1, or `CHILDREN_MANY`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn children(self) -> u16 {
        (self.0 & Self::CHILDREN_MASK) >> Self::CHILDREN_SHIFT
    }

    /// These facts with `children` as the child count.
    pub(in crate::vm) fn with_children(self, children: u16) -> Self {
        Self((self.0 & !Self::CHILDREN_MASK) | (children << Self::CHILDREN_SHIFT))
    }

    /// The dictionary trigger, in the top three bits: zero for none, else the trigger's
    /// index plus one. Set per shape (`Shape::child`), not by `extended_by`.
    pub(in crate::vm) const DICTIONARY_SHIFT: u32 = 13;
    pub(in crate::vm) const DICTIONARY_MASK: u16 = 0b111 << Self::DICTIONARY_SHIFT;

    /// These facts with `trigger` as the dictionary trigger.
    pub(in crate::vm) fn with_dictionary_trigger(self, trigger: Option<DictionaryTrigger>) -> Self {
        let code: u16 = match trigger {
            None => 0,
            Some(DictionaryTrigger::PropertyCount) => 1,
            Some(DictionaryTrigger::DeletionPattern) => DICTIONARY_TRIGGER_DELETION_PATTERN,
            Some(DictionaryTrigger::PrototypeUse) => DICTIONARY_TRIGGER_PROTOTYPE_USE,
            Some(DictionaryTrigger::ModuleNamespace) => DICTIONARY_TRIGGER_MODULE_NAMESPACE,
        };
        Self((self.0 & !Self::DICTIONARY_MASK) | (code << Self::DICTIONARY_SHIFT))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn dictionary_trigger(self) -> Option<DictionaryTrigger> {
        match (self.0 & Self::DICTIONARY_MASK) >> Self::DICTIONARY_SHIFT {
            0 => None,
            1 => Some(DictionaryTrigger::PropertyCount),
            DICTIONARY_TRIGGER_DELETION_PATTERN => Some(DictionaryTrigger::DeletionPattern),
            DICTIONARY_TRIGGER_PROTOTYPE_USE => Some(DictionaryTrigger::PrototypeUse),
            _ => Some(DictionaryTrigger::ModuleNamespace),
        }
    }

    #[inline]
    pub(in crate::vm) fn is_dictionary(self) -> bool {
        self.0 & Self::DICTIONARY_MASK != 0
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn metatable(self) -> bool {
        self.0 & Self::METATABLE != 0
    }

    pub(in crate::vm) fn accessor_pairs(self) -> bool {
        self.0 & Self::ACCESSOR_PAIRS != 0
    }
    pub(in crate::vm) fn accessors(self) -> bool {
        self.0 & Self::ACCESSORS != 0
    }
    pub(in crate::vm) fn default_attributes(self) -> bool {
        self.0 & Self::NON_DEFAULT_ATTRIBUTES == 0
    }
    pub(in crate::vm) fn deletions(self) -> bool {
        self.0 & Self::DELETIONS != 0
    }
    #[quench_macros::test_visible]
    pub(in crate::vm) fn may_have_gc_roots(self) -> bool {
        self.0 & Self::MAY_HAVE_GC_ROOTS != 0
    }
    pub(in crate::vm) fn slot_getters(self) -> bool {
        self.0 & Self::SLOT_GETTERS != 0
    }
    pub(in crate::vm) fn function_named(self) -> bool {
        self.0 & Self::FUNCTION_NAMED != 0
    }
    pub(in crate::vm) fn name_reconfigured(self) -> bool {
        self.0 & Self::NAME_RECONFIGURED != 0
    }
    pub(in crate::vm) fn length_reconfigured(self) -> bool {
        self.0 & Self::LENGTH_RECONFIGURED != 0
    }
    pub(in crate::vm) fn has_symbol_key(self) -> bool {
        self.0 & Self::HAS_SYMBOL_KEY != 0
    }
}

/// `bit` when a transition introduces its fact, else no bit.
const fn introduced(fact: bool, bit: u16) -> u16 {
    if fact { bit } else { 0 }
}

/// Each shape's storage length and its parent's id and length, in table order (a parent
/// precedes its children): the table as the heap registers slot owners from it.
pub(in crate::vm) fn shape_layouts(shapes: &[Shape]) -> Vec<(usize, Option<(ShapeId, usize)>)> {
    shapes
        .iter()
        .map(|shape| {
            (
                shape.storage_len(),
                shape
                    .parent()
                    .map(|parent| (parent, shapes[parent.index()].storage_len())),
            )
        })
        .collect()
}

#[quench_macros::test_visible]
pub(in crate::vm) struct Shape {
    /// The shape this one extends, as its raw id; `NO_PARENT_SHAPE` for the root (`parent`).
    pub(in crate::vm) parent: u32,
    pub(in crate::vm) transition: ShapeTransition,
    /// Property slots an object of this shape stores (slot indices are `u32`).
    pub(in crate::vm) storage_len: u32,
    /// The chain's facts and, in its top bits, the dictionary trigger
    /// (`ShapeFacts::dictionary_trigger`).
    pub(in crate::vm) facts: ShapeFacts,
    /// This immutable shape's lazily derived memos in one word (`ShapeMemo`): its own data
    /// `prototype` slot, whether its keys include an array-index name, and the long walks
    /// spent toward a lookup index.
    pub(in crate::vm) memo: std::cell::Cell<u16>,
    pub(in crate::vm) lookup_index: OnceCell<Box<ShapeLookupIndex>>,
    /// The latest shared child, or `NO_LAST_CHILD`. It is the entire index until
    /// a second transition branches from this shape.
    pub(in crate::vm) last_child: std::cell::Cell<u32>,
}

// Every object layout and property key costs one shape; keep the record compact: 4 (parent)
// + 24 (transition) + 4 (storage_len) + 2 (facts with the dictionary trigger) + 2 (memo) + 8
// (lookup index) + 4 (last child) = 48, where separate memo and trigger fields made 56.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Shape>() == 48);

/// The root shape: the table's first entry, and the parent every chain starts from.
pub(in crate::vm) const ROOT_SHAPE: ShapeId = ShapeId::from_raw(0);

/// `Shape::parent` of the root shape.
pub(in crate::vm) const NO_PARENT_SHAPE: u32 = u32::MAX;

/// `Shape::last_child` before the shape has a cached transition.
pub(in crate::vm) const NO_LAST_CHILD: u32 = u32::MAX;

pub(in crate::vm) const PROTOTYPE_SLOT_UNKNOWN: u32 = u32::MAX;

pub(in crate::vm) const PROTOTYPE_SLOT_NONE: u32 = u32::MAX - 1;

/// The bits of `Shape::memo`. The `prototype` slot memo takes the low ten bits: a slot below
/// `MEMO_PROTOTYPE_NONE` is memoized as itself, a slot at or past it (a function with a
/// thousand own properties before `prototype`) is never memoized and is derived again.
pub(in crate::vm) struct ShapeMemo;

impl ShapeMemo {
    pub(in crate::vm) const PROTOTYPE_MASK: u16 = (1 << 10) - 1;
    pub(in crate::vm) const PROTOTYPE_UNKNOWN: u16 = Self::PROTOTYPE_MASK;
    pub(in crate::vm) const PROTOTYPE_NONE: u16 = Self::PROTOTYPE_MASK - 1;
    pub(in crate::vm) const LONG_WALKS_SHIFT: u32 = 12;
    pub(in crate::vm) const LONG_WALKS_MAX: u8 = 15;
    pub(in crate::vm) const INITIAL: u16 = Self::PROTOTYPE_UNKNOWN;
    pub(in crate::vm) const LONG_WALKS_MASK: u16 = 0xF;
}

// The long-walk count reaches `SHAPE_INDEX_LONG_WALKS` in its four bits.
const _: () = assert!(object::SHAPE_INDEX_LONG_WALKS <= ShapeMemo::LONG_WALKS_MAX);

/// The shape table's initial capacity, above what a builtin realm uses (about 1900 shapes).
/// A table this large is mapped by the allocator on its own, so it grows by remapping in
/// place, never leaving a copied-out table behind, and only the shapes in use are resident.
pub(in crate::vm) const SHAPE_TABLE_CAPACITY: usize = 4096;

impl Shape {
    pub(in crate::vm) fn root() -> Self {
        Self::child(None, ShapeTransition::Root, 0, None, ShapeFacts::default())
    }

    /// A shape table holding the root shape.
    pub(in crate::vm) fn table() -> Vec<Self> {
        let mut table = Vec::with_capacity(SHAPE_TABLE_CAPACITY);
        table.push(Self::root());
        table
    }

    /// Publish an entry and return its dense id in one operation. The table
    /// itself carries the next index across reset, restore and compaction.
    #[inline]
    pub(in crate::vm) fn push(table: &mut Vec<Self>, child: Self) -> ShapeId {
        let next = u32::try_from(table.len()).expect("shape table exceeds u32");
        let id = quench_edge::ShapeMint::resumed(next).mint();
        table.push(child);
        id
    }

    /// The shape this one extends; `None` for the root.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn parent(&self) -> Option<ShapeId> {
        (self.parent != NO_PARENT_SHAPE).then(|| ShapeId::from_raw(self.parent))
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn storage_len(&self) -> usize {
        self.storage_len as usize
    }

    /// What made this shape and its descendants dictionaries, if anything did.
    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn dictionary_trigger(&self) -> Option<DictionaryTrigger> {
        self.facts.dictionary_trigger()
    }

    /// Whether this shape is a dictionary's (`dictionary_trigger`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn is_dictionary(&self) -> bool {
        self.facts.is_dictionary()
    }

    /// The memo of this shape's own data `prototype` slot: `PROTOTYPE_SLOT_UNKNOWN` until
    /// derived, `PROTOTYPE_SLOT_NONE` when absent or an accessor.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn prototype_slot(&self) -> u32 {
        match self.memo.get() & ShapeMemo::PROTOTYPE_MASK {
            ShapeMemo::PROTOTYPE_UNKNOWN => PROTOTYPE_SLOT_UNKNOWN,
            ShapeMemo::PROTOTYPE_NONE => PROTOTYPE_SLOT_NONE,
            slot => u32::from(slot),
        }
    }

    /// Memoizes `slot` as `prototype_slot`; a slot past the memo's range stays unknown.
    pub(in crate::vm) fn set_prototype_slot(&self, slot: u32) {
        let bits = match slot {
            PROTOTYPE_SLOT_NONE => ShapeMemo::PROTOTYPE_NONE,
            slot if slot < u32::from(ShapeMemo::PROTOTYPE_NONE) => slot as u16,
            _ => return,
        };
        self.memo
            .set((self.memo.get() & !ShapeMemo::PROTOTYPE_MASK) | bits);
    }

    /// Lookups that walked at least `SHAPE_INDEX_WALK_DISTANCE` transitions from this shape
    /// before it had an index.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn long_walks(&self) -> u8 {
        (self.memo.get() >> ShapeMemo::LONG_WALKS_SHIFT) as u8
    }

    pub(in crate::vm) fn set_long_walks(&self, walks: u8) {
        let walks = u16::from(walks.min(ShapeMemo::LONG_WALKS_MAX));
        self.memo.set(
            (self.memo.get() & !(ShapeMemo::LONG_WALKS_MASK << ShapeMemo::LONG_WALKS_SHIFT))
                | (walks << ShapeMemo::LONG_WALKS_SHIFT),
        );
    }

    pub(in crate::vm) fn child(
        parent: Option<ShapeId>,
        transition: ShapeTransition,
        storage_len: usize,
        dictionary_trigger: Option<DictionaryTrigger>,
        parent_facts: ShapeFacts,
    ) -> Self {
        Self {
            parent: parent.map_or(NO_PARENT_SHAPE, ShapeId::raw),
            transition,
            storage_len: u32::try_from(storage_len).expect("object property index exceeds u32"),
            facts: parent_facts
                .extended_by(transition)
                .with_children(0)
                .with_dictionary_trigger(dictionary_trigger),
            memo: std::cell::Cell::new(ShapeMemo::INITIAL),
            lookup_index: OnceCell::new(),
            last_child: std::cell::Cell::new(NO_LAST_CHILD),
        }
    }
}

#[test]
fn compact_adds_project_the_same_facts_as_full_descriptors() {
    use property_key::PropertyKey;

    let atom = Atom::from_raw(0);
    for bits in u8::MIN..=u8::MAX {
        let attributes = AddAttributes::from_bits(bits);
        let descriptor = ShapeTransition::Descriptor { slot: SlotIndex::from_word(0), attributes: attributes.shape() };
        let expected = ShapeFacts::default().extended_by(descriptor);
        for key in [
            PropertyKey::String(atom),
            PropertyKey::Symbol(Value::TRUE),
            PropertyKey::Private(Value::TRUE, atom),
            PropertyKey::Private(super::meta_hooks::METATABLE_HOME, atom),
        ] {
            let add = ShapeTransition::Add { key, slot: SlotIndex::from_word(0), attributes };
            let facts = ShapeFacts::default().extended_by(add);
            assert_eq!(facts.may_have_gc_roots(), key.gc_value().is_some());
            assert_eq!(facts.has_symbol_key(), !matches!(key, PropertyKey::String(_)));
            assert_eq!(facts.metatable(), matches!(key, PropertyKey::Private(home, _)
                if home.to_bits() == super::meta_hooks::METATABLE_HOME.to_bits()));
            let key_bits = ShapeFacts::MAY_HAVE_GC_ROOTS | ShapeFacts::HAS_SYMBOL_KEY | ShapeFacts::METATABLE;
            assert_eq!(facts.0 & !key_bits, expected.0);
            assert_eq!(facts.extended_by(add).0, facts.0);
        }
    }
}
