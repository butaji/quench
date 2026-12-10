//! Shape records: the shape tree, its facts, its lookup index and its memo.

use super::shape_lookup::set_stored_attributes;
use super::*;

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
    pub(in crate::vm) fn new(
        entries: Vec<(property_key::PropertyKey, u32)>,
        attributes: Vec<Option<ShapeAttributes>>,
    ) -> Self {
        let mut positions = hashbrown::HashTable::with_capacity(entries.len());
        for (position, &(key, _)) in entries.iter().enumerate() {
            let position = u32::try_from(position).expect("shape width fits u32");
            positions.insert_unique(Self::key_hash(key), position, |&position| {
                Self::key_hash(entries[position as usize].0)
            });
        }
        Self {
            entries,
            positions,
            attributes,
            edits: 0,
        }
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
                let position = u32::try_from(self.entries.len()).expect("shape width fits u32");
                self.entries.push((key, slot));
                let entries = &self.entries;
                self.positions
                    .insert_unique(Self::key_hash(key), position, |&position| {
                        Self::key_hash(entries[position as usize].0)
                    });
                self.record_attributes(slot, attributes.shape());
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
    pub(in crate::vm) fn record_attributes(&mut self, slot: u32, attributes: ShapeAttributes) {
        let stored = (attributes != DEFAULT_SHAPE_ATTRIBUTES).then_some(attributes);
        set_stored_attributes(&mut self.attributes, slot, stored);
    }
    #[inline(always)]
    pub(in crate::vm) fn entry_position(&self, key: property_key::PropertyKey) -> Option<usize> {
        self.positions
            .find(Self::key_hash(key), |&position| {
                self.entries[position as usize].0 == key
            })
            .map(|&position| position as usize)
    }
    #[inline(always)]
    pub(in crate::vm) fn slot(&self, key: property_key::PropertyKey) -> Option<u32> {
        self.entry_position(key)
            .map(|position| self.entries[position].1)
    }
    #[cfg(feature = "profile-memory")]
    pub(in crate::vm) fn payload_capacity_bytes(&self) -> usize {
        self.entries.capacity() * size_of::<(property_key::PropertyKey, u32)>()
            + self.positions.capacity() * (size_of::<u32>() + 1)
            + self.attributes.capacity() * size_of::<Option<ShapeAttributes>>()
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

    pub(in crate::vm) fn extended_by(self, transition: ShapeTransition) -> Self {
        Self(self.0 | Self::slot_facts(transition) | Self::function_facts(transition))
    }

    /// The facts a transition introduces about the chain's slots: their values, attributes and
    /// accessors, and deletions.
    pub(in crate::vm) fn slot_facts(transition: ShapeTransition) -> u16 {
        let descriptor = |test: fn(ShapeAttributes) -> bool| matches!(transition, ShapeTransition::Descriptor { attributes, .. } if test(attributes));
        introduced(transition.introduces_gc_roots(), Self::MAY_HAVE_GC_ROOTS)
            | introduced(
                matches!(transition, ShapeTransition::Add { attributes, .. } if attributes != DEFAULT_DATA_ATTRIBUTES)
                    || descriptor(|attributes| attributes != DEFAULT_SHAPE_ATTRIBUTES),
                Self::NON_DEFAULT_ATTRIBUTES,
            )
            | introduced(descriptor(ShapeAttributes::slot_getter), Self::SLOT_GETTERS)
            | introduced(
                descriptor(|attributes| attributes.accessor),
                Self::ACCESSORS,
            )
            | introduced(
                descriptor(|attributes| {
                    attributes.table_accessors() || attributes.slot_accessor_pair()
                }),
                Self::ACCESSOR_PAIRS,
            )
            | introduced(transition.is_deletion(), Self::DELETIONS)
    }

    /// The facts a transition introduces about the function's own `name` and `length`, and
    /// about symbol keys.
    pub(in crate::vm) fn function_facts(transition: ShapeTransition) -> u16 {
        introduced(
            matches!(transition, ShapeTransition::FunctionName { .. }),
            Self::FUNCTION_NAMED,
        ) | introduced(
            matches!(transition, ShapeTransition::FunctionNameReconfigured),
            Self::NAME_RECONFIGURED,
        ) | introduced(
            matches!(transition, ShapeTransition::FunctionLengthReconfigured),
            Self::LENGTH_RECONFIGURED,
        ) | introduced(
            matches!(transition, ShapeTransition::Add { key, .. } if !matches!(key, property_key::PropertyKey::String(_))),
            Self::HAS_SYMBOL_KEY,
        )
    }

    /// The child count, in bits 10 and 11: none, exactly one, or `CHILDREN_MANY` for two or more,
    /// which saturates. Set per shape by `push_child` as its children are added, and never
    /// inherited: `Shape::child` clears the bits `extended_by` copies from the parent.
    pub(in crate::vm) const CHILDREN_SHIFT: u32 = 10;
    pub(in crate::vm) const CHILDREN_MASK: u16 = 0b11 << Self::CHILDREN_SHIFT;
    pub(in crate::vm) const CHILDREN_MANY: u16 = 2;

    /// The child count: 0, 1, or `CHILDREN_MANY`.
    #[inline(always)]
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

    #[inline(always)]
    pub(in crate::vm) fn dictionary_trigger(self) -> Option<DictionaryTrigger> {
        match (self.0 & Self::DICTIONARY_MASK) >> Self::DICTIONARY_SHIFT {
            0 => None,
            1 => Some(DictionaryTrigger::PropertyCount),
            DICTIONARY_TRIGGER_DELETION_PATTERN => Some(DictionaryTrigger::DeletionPattern),
            DICTIONARY_TRIGGER_PROTOTYPE_USE => Some(DictionaryTrigger::PrototypeUse),
            _ => Some(DictionaryTrigger::ModuleNamespace),
        }
    }

    #[inline(always)]
    pub(in crate::vm) fn is_dictionary(self) -> bool {
        self.0 & Self::DICTIONARY_MASK != 0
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
pub(in crate::vm) fn introduced(fact: bool, bit: u16) -> u16 {
    if fact { bit } else { 0 }
}

/// Each shape's storage length and its parent's id and length, in table order (a parent
/// precedes its children): the table as the heap registers slot owners from it.
pub(in crate::vm) fn shape_layouts(shapes: &[Shape]) -> Vec<(usize, Option<(u32, usize)>)> {
    shapes
        .iter()
        .map(|shape| {
            (
                shape.storage_len(),
                shape
                    .parent()
                    .map(|parent| (parent, shapes[parent as usize].storage_len())),
            )
        })
        .collect()
}

#[quench_macros::test_visible]
pub(in crate::vm) struct Shape {
    /// The shape this one extends; `NO_PARENT_SHAPE` for the root.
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
    /// The child of this shape's latest cached transition (`NO_LAST_CHILD` before one), tried
    /// before the transition index: objects of one layout grow by the same keys in turn.
    pub(in crate::vm) last_child: std::cell::Cell<u32>,
}

// Every object layout and property key costs one shape; keep the record compact: 4 (parent)
// + 24 (transition) + 4 (storage_len) + 2 (facts with the dictionary trigger) + 2 (memo) + 8
// (lookup index) + 4 (last child) = 48, where separate memo and trigger fields made 56.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Shape>() == 48);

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
    pub(in crate::vm) const INDEX_KEYS_SHIFT: u32 = 10;
    pub(in crate::vm) const INDEX_KEYS_MASK: u16 = 0b11 << Self::INDEX_KEYS_SHIFT;
    pub(in crate::vm) const LONG_WALKS_SHIFT: u32 = 12;
    pub(in crate::vm) const LONG_WALKS_MAX: u8 = 15;
    pub(in crate::vm) const INITIAL: u16 = Self::PROTOTYPE_UNKNOWN;
    pub(in crate::vm) const INDEX_KEYS_FOUND: u16 = 2;
    pub(in crate::vm) const INDEX_KEYS_NOT_FOUND: u16 = 1;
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

    #[inline(always)]
    pub(in crate::vm) fn parent(&self) -> Option<u32> {
        (self.parent != NO_PARENT_SHAPE).then_some(self.parent)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn storage_len(&self) -> usize {
        self.storage_len as usize
    }

    /// What made this shape and its descendants dictionaries, if anything did.
    #[quench_macros::test_visible]
    #[inline(always)]
    pub(in crate::vm) fn dictionary_trigger(&self) -> Option<DictionaryTrigger> {
        self.facts.dictionary_trigger()
    }

    /// Whether this shape is a dictionary's (`dictionary_trigger`).
    #[inline(always)]
    pub(in crate::vm) fn is_dictionary(&self) -> bool {
        self.facts.is_dictionary()
    }

    /// The memo of this shape's own data `prototype` slot: `PROTOTYPE_SLOT_UNKNOWN` until
    /// derived, `PROTOTYPE_SLOT_NONE` when absent or an accessor.
    #[inline(always)]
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

    /// The memo of whether this shape's keys include an array-index name, once derived.
    #[inline(always)]
    pub(in crate::vm) fn index_keys(&self) -> Option<bool> {
        match (self.memo.get() & ShapeMemo::INDEX_KEYS_MASK) >> ShapeMemo::INDEX_KEYS_SHIFT {
            0 => None,
            1 => Some(false),
            _ => Some(true),
        }
    }

    pub(in crate::vm) fn set_index_keys(&self, found: bool) {
        let bits: u16 = (if found {
            ShapeMemo::INDEX_KEYS_FOUND
        } else {
            ShapeMemo::INDEX_KEYS_NOT_FOUND
        }) << ShapeMemo::INDEX_KEYS_SHIFT;
        self.memo
            .set((self.memo.get() & !ShapeMemo::INDEX_KEYS_MASK) | bits);
    }

    /// Lookups that walked at least `SHAPE_INDEX_WALK_DISTANCE` transitions from this shape
    /// before it had an index.
    #[inline(always)]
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
        parent: Option<u32>,
        transition: ShapeTransition,
        storage_len: usize,
        dictionary_trigger: Option<DictionaryTrigger>,
        parent_facts: ShapeFacts,
    ) -> Self {
        Self {
            parent: parent.unwrap_or(NO_PARENT_SHAPE),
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

/// Appends `child` to the shape table, counting it among its parent's children
/// (`ShapeFacts::children`). A parent's first child is also its `last_child`, so a walk down a
/// chain of single children (`Vm::predicted_run_capacity`) finds the child without the
/// transition index. Every shape made from a parent is appended here, so the counts are exact
/// for the table as it stands.
pub(crate) fn push_child(shapes: &mut Vec<Shape>, child: Shape) {
    let id = u32::try_from(shapes.len()).expect("object shape table exhausted");
    if let Some(parent) = child.parent() {
        let entry = &mut shapes[parent as usize];
        let children = entry.facts.children();
        if children == 0 {
            entry.last_child.set(id);
        }
        entry.facts = entry
            .facts
            .with_children((children + 1).min(ShapeFacts::CHILDREN_MANY));
    }
    shapes.push(child);
}
