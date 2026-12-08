use super::dispatch_frame::this_is_fixed;
pub use super::field_cache::FieldCacheProbe;
use super::field_stubs::POLYMORPHIC_HIT_TIER;
use super::property_key::PropertyKey;
pub(super) use super::shape_lookup::derive_shape_lookup_index;
use super::*;
use crate::value::HeapReference;
#[path = "object/accessor_field_cache.rs"]
mod accessor_field_cache;
#[path = "object/atom_shape_slots.rs"]
mod atom_shape_slots;
#[path = "object/cached_field_stores.rs"]
mod cached_field_stores;
mod field_add_cold;
#[path = "object/field_add_fills.rs"]
mod field_add_fills;
#[path = "object/field_add_hits.rs"]
mod field_add_hits;
#[path = "object/field_cache_invalidation.rs"]
mod field_cache_invalidation;
#[path = "object/field_census.rs"]
mod field_census;
#[path = "object/field_miss_records.rs"]
mod field_miss_records;
#[path = "object/field_store_hits.rs"]
mod field_store_hits;
#[path = "object/holder_hints.rs"]
mod holder_hints;
mod index_proofs;
#[path = "object/inherited_field_hits.rs"]
mod inherited_field_hits;
#[path = "object/inherited_field_records.rs"]
mod inherited_field_records;
#[path = "object/literal_and_own_reads.rs"]
mod literal_and_own_reads;
mod mru_chain;
#[path = "object/native_field_loads.rs"]
mod native_field_loads;
mod nested_field_hits;
#[path = "object/own_field_hits.rs"]
mod own_field_hits;
#[path = "object/polymorphic_field_lookup.rs"]
mod polymorphic_field_lookup;
#[path = "object/primitive_field_hits.rs"]
mod primitive_field_hits;
mod property_attributes;
mod property_set;
#[path = "object/property_set_entry.rs"]
mod property_set_entry;
#[path = "object/set_field_paths.rs"]
mod set_field_paths;
mod shape_diagnostics;
mod shape_edits;
use field_census::{cached_holder_matches, declared_field_type, holder_layout_id, keyed_add_index};
#[path = "object/shape_storage.rs"]
mod shape_storage;
#[path = "object/this_binding.rs"]
mod this_binding;
pub(super) use mru_chain::MRU_CHAIN_END;
use mru_chain::record_mru_entry;
/// The slot word of a stored field entry: the slot in the low half, a store class in byte 2
/// (`general_store`), and in byte 3 how many places of a lane body's leaves named the site
/// (`Vm::note_field_leave`), written on that path only and kept across refills.
pub(super) const FIELD_LEAVES_SHIFT: u32 = 24; // AUDIT(TOD-2541 #21) open work order (do it, then delete this comment; never delete it unfixed): Move the field-cache leaves byte into staged/field_cache_layout and derive FIELD_LEAVES_SHIFT there, not from a second const.
pub const FIELD_BYTE: u32 = 0xff; // AUDIT(TOD-2541 #21) open work order (do it, then delete this comment; never delete it unfixed): Move the leaves byte mask into staged/field_cache_layout beside the shift; extend the decode-location test to cover it.

const PRIVATE_NAME_PREFIX: &str = "\0quench:private:"; // AUDIT(TOD-2540 #69) open work order (do it, then delete this comment; never delete it unfixed): Replace the NUL-prefix binding kind with an atom-kind column set at intern, then delete this prefix const.

/// Bit set of facts derived from an atom's text; `DERIVED` marks the set as computed.
#[derive(Clone, Copy)]
pub struct AtomClass(u8);

impl AtomClass {
    const DERIVED: u8 = 1 << 0;
    pub const PRIVATE: u8 = 1 << 1;
    pub const ARRAY_INDEX: u8 = 1 << 2;
    pub(super) const TYPED_ARRAY_INDEX: u8 = 1 << 3;
    pub(super) const RESTRICTED_FUNCTION_PROPERTY: u8 = 1 << 4;
    /// Names that exotic or accessor-backed built-in receivers (array `length`, collection
    /// `size`, buffer and view geometry) answer outside ordinary shape storage, so field
    /// caches never record them.
    pub const VIRTUAL_FIELD: u8 = 1 << 5;
    /// The compiler's hidden name for a named function expression's own immutable binding.
    pub(super) const SELF_BINDING: u8 = 1 << 6;
    /// Engine-internal names, which begin with NUL and never name a source binding.
    pub const INTERNAL: u8 = 1 << 7;
    /// The names whose answer a holder's exotic kind or array and typed-array index rules
    /// decide, beyond its shape: `shape_property_lookup` excludes them per receiver family, so
    /// a field cache hit reads its holder through the lookup for them (`non_record_hit_holder`).
    pub(super) const FAMILY_SENSITIVE: u8 = Self::PRIVATE
        | Self::ARRAY_INDEX
        | Self::TYPED_ARRAY_INDEX
        | Self::RESTRICTED_FUNCTION_PROPERTY
        | Self::VIRTUAL_FIELD;

    #[inline(always)]
    pub fn contains(self, bits: u8) -> bool {
        self.0 & bits == bits
    }

    #[inline(always)]
    pub(super) fn intersects(self, bits: u8) -> bool {
        self.0 & bits != 0
    }
}
/// The shape of an object without properties, where every literal shape starts.
const EMPTY_SHAPE: u32 = 0;
/// Transitions a shape lookup may walk before the walk counts as long.
pub(super) const SHAPE_INDEX_WALK_DISTANCE: usize = 32;
/// Long walks from one shape after which that shape gets a lookup index.
pub(super) const SHAPE_INDEX_LONG_WALKS: u8 = 8;
#[quench_macros::test_visible]
pub(super) const FIELD_CACHE_SLOT_CAPACITY: usize = u16::MAX as usize + 1;
/// `AccessorFieldCache::holder` of an accessor the receiver holds itself.
pub(super) const OWN_ACCESSOR: Value = Value::UNDEFINED;
/// The entry counts that bound `field_site_report`'s size buckets: a site of at most 2 entries,
/// of at most 4, of at most 16, and of more is in the next bucket after each bound, the last
/// bucket taking the rest.
const FIELD_SITE_BUCKET_BOUNDS: [usize; 3] = [2, 4, 16];
/// The neighbouring entries `field_site_report` compares as one window.
const FIELD_SITE_PAIR: usize = 2;

/// The polymorphic site counts `field_site_report` prints.
struct FieldSiteCensus {
    sizes: [usize; FIELD_SITE_BUCKET_BOUNDS.len() + 1],
    own: usize,
    one_slot: usize,
    holders: usize,
    overflowed: usize,
}

/// The `field_site_report` size bucket of a site with `len` recorded entries.
fn field_site_bucket(len: usize) -> usize {
    FIELD_SITE_BUCKET_BOUNDS
        .iter()
        .position(|&bound| len <= bound)
        .unwrap_or(FIELD_SITE_BUCKET_BOUNDS.len())
}

struct FieldCacheHit {
    value: Value,
    tier: u8,
    depth: u16,
}

/// Which of a polymorphic site's entries answered a read (`Vm::hinted_polymorphic_field_hit`).
#[derive(Clone, Copy)]
pub enum PolymorphicHit {
    /// The own entry the reading record keeps as its hint.
    Hint,
    /// Another own entry, of the receiver's exact shape, with the receiver's layout id
    /// (`Object::hint_shape`), which a lane record keeps as its hint (`PolymorphicHit::hint`).
    Own { entry: FieldCache, layout: u32 },
    /// An entry of the receiver's immediate prototype, of both exact shapes.
    Holder(FieldCache),
}

impl PolymorphicHit {
    /// The own hit at `slot` of `receiver`, whose exact shape an entry matched: that match
    /// rules out dictionary storage, so its layout id names shape and form at once.
    #[inline]
    pub(crate) fn own(receiver: &Object, slot: u16) -> Self {
        Self::Own {
            entry: FieldCache::own(receiver.exact_shape(), slot),
            layout: receiver.hint_shape(),
        }
    }

    /// An own hit's entry as a lane record's hint: keyed by the receiver's layout id, which the
    /// hinted hits compare whole (`hinted_polymorphic_field_hit`). `None` for the other hits.
    #[inline]
    pub fn hint(self) -> Option<FieldCache> {
        match self {
            Self::Own { entry, layout } => Some(FieldCache {
                receiver: layout,
                ..entry
            }),
            Self::Hint | Self::Holder(_) => None,
        }
    }
}

/// What a walk of an inherited entry's chain proved (`Vm::prove_inherited_chain`).
#[derive(Clone, Copy)]
struct InheritedChainProof {
    index: u32,
    prototype: Value,
    holder: Value,
    depth: u8,
}

enum FieldCacheRead {
    Proxy,
    Generic,
    StringGeneric,
    Miss(usize),
    StringMiss { prototype: Value, site: usize },
    Hit(FieldCacheHit),
}

/// What the typed array step of `set_property_with_receiver` decides on its target.
enum TypedArrayTargetSet {
    /// The write settled with this result.
    Settled(bool),
    /// The name is an index inside the target's typed array.
    InRange,
    /// The name is not a typed array index, so the ordinary lookup decides.
    Ordinary,
}

/// The owner `set_property_with_receiver`'s prototype walk settles on, or the owner it found.
enum OrdinarySetOwner {
    Settled(bool),
    Found(Option<(Value, PropertyAttributes)>),
}

/// One level of `set_property_with_receiver`'s prototype walk.
enum OrdinarySetLevel {
    /// The write settled with this result.
    Settled(bool),
    /// The level holds the name with these attributes.
    Held(PropertyAttributes),
    /// The name is not held here, and the walk goes on to this prototype.
    Next(Value),
    /// The name is not held anywhere on the chain.
    End,
}

/// A census of shape creations by transition key (`QUENCH_TRACE=shapes`, `profile-memory`):
/// which operations keep making a shape instead of finding it in the cached child index.
#[cfg(feature = "profile-memory")]
mod shape_trace;

#[inline(always)] // AUDIT(TOD-2541 #21) open work order (do it, then delete this comment; never delete it unfixed): Move the receiver<<32|holder pair-key packing into staged/field_cache_layout and extend the decode-location test to it.
fn field_cache_key(receiver: u32, holder: u32) -> u64 {
    (u64::from(receiver) << u32::BITS) | u64::from(holder)
}

impl FieldCacheSet {
    pub(super) fn with_pair(first: FieldCache, second: FieldCache) -> Self {
        let mut entries = [EMPTY_CACHE; crate::vm::tier_policy::POLYMORPHISM];
        entries[0] = first;
        entries[1] = second;
        Self {
            len: FIELD_SITE_PAIR as u8,
            holds_own: first.holder == NO_FIELD_HOLDER || second.holder == NO_FIELD_HOLDER,
            entries,
            overflow: None,
        }
    }
    /// The inline entries recorded so far. A walk of `len` entries without a slice bound,
    /// which would add a panic call to every lane read that inlines it.
    #[inline(always)]
    pub(in crate::vm) fn recorded(&self) -> impl Iterator<Item = &FieldCache> {
        self.entries.iter().take(usize::from(self.len))
    }
    #[quench_macros::test_visible]
    #[inline(always)]
    pub(in crate::vm) fn get(&self, receiver: u32, holder: u32) -> Option<FieldCache> {
        let key = field_cache_key(receiver, holder);
        if let Some(entries) = &self.overflow {
            return entries.get(&key).copied();
        }
        self.recorded()
            .find(|entry| entry.receiver == receiver && entry.holder == holder)
            .copied()
    }
    pub(super) fn insert(&mut self, cache: FieldCache) {
        self.holds_own |= cache.holder == NO_FIELD_HOLDER;
        let key = field_cache_key(cache.receiver, cache.holder);
        if let Some(entries) = &mut self.overflow {
            let room = entries.len() < FIELD_MEGAMORPHIC_LIMIT;
            match entries.entry(key) {
                std::collections::hash_map::Entry::Occupied(mut slot) => {
                    slot.insert(cache);
                }
                std::collections::hash_map::Entry::Vacant(slot) if room => {
                    slot.insert(cache);
                }
                std::collections::hash_map::Entry::Vacant(_) => {}
            }
            return;
        }
        if let Some(entry) = self.entries[..usize::from(self.len)]
            .iter_mut()
            .find(|entry| entry.receiver == cache.receiver && entry.holder == cache.holder)
        {
            *entry = cache;
        } else if usize::from(self.len) < crate::vm::tier_policy::POLYMORPHISM {
            self.entries[usize::from(self.len)] = cache;
            self.len += 1;
        } else {
            let mut entries = FxHashMap::default();
            entries.extend(
                self.entries
                    .iter()
                    .map(|entry| (field_cache_key(entry.receiver, entry.holder), *entry)),
            );
            entries.insert(key, cache);
            self.overflow = Some(Box::new(entries));
        }
    }
    #[cfg(any(feature = "profile-memory", test))]
    pub(in crate::vm) fn len(&self) -> usize {
        self.overflow
            .as_ref()
            .map_or_else(|| usize::from(self.len), |entries| entries.len())
    }
}

impl Vm {
    /// The own data field of a direct object that the site's primary entry names: the read
    /// `cached_field_hit` answers first, without its other tiers.
    #[inline(always)]
    pub fn primary_own_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        debug_assert!(self.field_cache_index(site) < self.field.caches.len());
        let (entries, records) = (
            self.active.field_entries as u64,
            self.heap.object_record_base()? as u64,
        );
        let offset = usize::from(site) as u64 * super::NATIVE_FIELD_CACHE_LAYOUT.entry_size as u64;
        // SAFETY: `active_field_entries` is the running program's table (`field_cache_entry`), the
        // site one of its sites, and the record table and arena the heap's own; the read ends here.
        let value = unsafe {
            crate::staged::concrete_site_own_read(
                self.heap.arena_values_base(),
                (entries, records),
                object,
                offset,
            )
        }?;
        #[cfg(feature = "profile-field-primitives")]
        self.profile
            .field_primitives
            .hit(crate::profile::field_primitives::Path::PrimaryOwnRead);
        self.profile.field_cache_hit(0, 0);
        Some(value)
    }

    /// The two reads of a nested lookup, `base.first.second`, through the primary entries of both
    /// sites: `primary_own_field_hit` of each, the tables proved once (`staged::entry::site_chain`).
    #[inline(always)]
    pub fn primary_own_chain_hit(
        &mut self,
        p: &ResidualProgram,
        base: Value,
        (first, second): (u16, u16),
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        let (entries, records) = (
            self.active.field_entries as u64,
            self.heap.object_record_base()? as u64,
        );
        let offset =
            |site: u16| u64::from(site) * super::NATIVE_FIELD_CACHE_LAYOUT.entry_size as u64;
        // SAFETY: as `primary_own_field_hit`, for both sites.
        let value = unsafe {
            crate::staged::concrete_site_own_chain(
                self.heap.arena_values_base(),
                (entries, records),
                base,
                (offset(first), offset(second)),
            )
        }?;
        // One hit for each of the two reads.
        self.profile.field_cache_hit(0, 0);
        self.profile.field_cache_hit(0, 0);
        Some(value)
    }
}

impl Vm {
    /// The field sites' polymorphism, for a diagnostics run (`QUENCH_TRACE=js-jit`): the
    /// polymorphic sites by how many receiver shapes they recorded, how many name only own
    /// fields and of those how many find the field at one slot in every shape (a layout whose
    /// subclasses share their parent's prefix reads them at a fixed offset), and how many name
    /// prototype-held fields.
    pub(super) fn field_site_report(&self) -> String {
        let FieldSiteCensus {
            sizes,
            overflowed,
            own,
            one_slot,
            holders,
        } = self.megamorphic_site_census();
        let [shapes_2, shapes_3_4, shapes_5_16, shapes_17_plus] = sizes;
        let reps = self.field_representation_line();
        reps + "\n"
            + &format!(
                "QUENCH_FIELD_SITES {{\"polymorphic\":{},\"shapes_2\":{},\"shapes_3_4\":{},\"shapes_5_16\":{},\"shapes_17_plus\":{},\"overflowed\":{overflowed},\"own_only\":{own},\"own_one_slot\":{one_slot},\"with_holders\":{holders}}}",
                self.field.megamorphic.len(),
                shapes_2,
                shapes_3_4,
                shapes_5_16,
                shapes_17_plus,
            )
    }

    /// The `QUENCH_FIELD_REPS` line: how many own field cache entries name a slot of each
    /// representation class, and how many slots no representation holds.
    fn field_representation_line(&self) -> String {
        use crate::typed_ir::SlotType;
        let classes = self.joined_slot_classes();
        let mut reps = [0_usize; SlotType::ALL.len()];
        let own_entries = (0..self.field.caches.len())
            .map(|index| self.field.caches.get(index))
            .chain(
                self.field
                    .megamorphic
                    .iter()
                    .flat_map(|set| set.recorded().copied().collect::<Vec<_>>()),
            )
            .filter(|cache| cache.receiver != NO_FIELD_RECEIVER && cache.holder == NO_FIELD_HOLDER);
        for cache in own_entries {
            reps[classes
                .get(&(cache.receiver, cache.slot))
                .copied()
                .unwrap_or(SlotType::None) as usize] += 1;
        }
        let classes = SlotType::ALL
            .iter()
            .map(|class| format!("\"{}\":{}", class.label(), reps[*class as usize]))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "QUENCH_FIELD_REPS {{{classes},\"unrepresented_slots\":{}}}",
            self.heap.unrepresented_slots()
        )
    }

    /// The representation each own field a cache entry names holds across the live objects
    /// of its shape, the join of their values' classes (`SlotType`).
    fn joined_slot_classes(
        &self,
    ) -> std::collections::HashMap<(u32, u16), crate::typed_ir::SlotType> {
        use crate::typed_ir::SlotType;
        let mut classes: std::collections::HashMap<(u32, u16), SlotType> =
            std::collections::HashMap::new();
        self.heap.for_each_live_object_record(|object| {
            let shape = object.exact_shape();
            if shape != object.shape() {
                return;
            }
            let Some(len) = self
                .shapes
                .get(shape as usize)
                .map(|shape| shape.storage_len())
            else {
                return;
            };
            for slot in 0..len {
                // SAFETY: an exact, non-dictionary shape holds `len` slots.
                let value = unsafe { self.heap.property_get_flat(object, slot) };
                if value.is_deleted() {
                    continue;
                }
                let class = SlotType::of(value);
                let joined = classes.entry((shape, slot as u16)).or_insert(class);
                *joined = joined.join(class);
            }
        });
        classes
    }
}
