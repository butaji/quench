//! Frontend-agnostic metadata hooks, raw value-keyed operations, and sequence border queries.

use super::property_key::PropertyKey;
use super::*;

mod descriptor;
mod invoke;
mod raw_ops;
mod sequence;

/// Number of hook slots in `MetaHook`.
pub const META_HOOK_COUNT: usize = 22;

/// Maximum recursive redirect depth for read/write hook indirection chains.
const MAX_META_CHAIN: usize = 2000;

/// Frontend-registered metadata hook slots attached to runtime descriptors and primitive prototypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MetaHook {
    Index = 0,
    NewIndex = 1,
    Call = 2,
    Add = 3,
    Sub = 4,
    Mul = 5,
    Div = 6,
    FloorDiv = 7,
    Mod = 8,
    Pow = 9,
    Neg = 10,
    BitAnd = 11,
    BitOr = 12,
    BitXor = 13,
    BitNot = 14,
    Shl = 15,
    Shr = 16,
    Concat = 17,
    Len = 18,
    Eq = 19,
    Lt = 20,
    Le = 21,
}

impl MetaHook {
    #[inline]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}

/// Per-VM metadata hook atoms, mutation guard flags, prototype atoms, and last deleted cursor hint.
#[derive(Debug, Default)]
pub(in crate::vm) struct MetaHookState {
    pub(in crate::vm) atoms: Option<Box<[Atom; META_HOOK_COUNT]>>,
    pub(in crate::vm) index_mutated: bool,
    pub(in crate::vm) newindex_installed: bool,
    pub(in crate::vm) eq_installed: bool,
    pub(in crate::vm) nil_retained_proto_epoch: Option<u64>,
    pub(in crate::vm) proto_mutated_after_nil: bool,
    pub(in crate::vm) prototype_atoms: Vec<u64>,
    /// Atoms some metatabled object holds as a retained `nil` slot: a prototype that gains one
    /// would be shadowed by it.
    pub(in crate::vm) nil_retained_atoms: Vec<u64>,
    pub(in crate::vm) last_deleted_named: Option<(Value, Atom)>,
    /// Meta-descriptors when they differ from `target.proto()` (self-proto descriptors need no entry).
    pub(in crate::vm) side_descriptors: FxHashMap<Value, Value>,
    /// Default meta-descriptor keyed by non-null `target.proto()`.
    pub(in crate::vm) proto_default_descriptors: FxHashMap<Value, Value>,
    /// Young owners present in `side_descriptors`, drained on minor GC so old entries are untouched.
    pub(in crate::vm) young_side_owners: Vec<Value>,
    /// Remembered old-owner -> young-descriptor edges in `side_descriptors` for minor GC roots.
    pub(in crate::vm) old_to_young_side_descriptors: Vec<(Value, Value)>,
    pub(in crate::vm) metatable_atom: Option<Atom>,
}

impl MetaHookState {
    pub(in crate::vm) fn clear_side_descriptors(&mut self) {
        self.side_descriptors.clear();
        self.proto_default_descriptors.clear();
        self.young_side_owners.clear();
        self.old_to_young_side_descriptors.clear();
    }
}

impl Vm {
    pub(in crate::vm) fn insert_side_descriptor(&mut self, target: Value, desc: Value) {
        let prev = self.atom.meta_hooks.side_descriptors.insert(target, desc);
        if !self.heap.is_old(target) {
            if prev.is_none() && self.atom.meta_hooks.young_side_owners.last() != Some(&target) {
                self.atom.meta_hooks.young_side_owners.push(target);
            }
        } else if desc.heap_index().is_some()
            && !self.heap.is_old(desc)
            && !self
                .atom
                .meta_hooks
                .old_to_young_side_descriptors
                .contains(&(target, desc))
        {
            self.atom
                .meta_hooks
                .old_to_young_side_descriptors
                .push((target, desc));
        }
    }

    pub(in crate::vm) fn remove_side_descriptor(&mut self, target: Value) {
        if !self.atom.meta_hooks.side_descriptors.is_empty() {
            self.atom.meta_hooks.side_descriptors.remove(&target);
        }
    }

    pub(in crate::vm) fn prune_side_descriptors(&mut self, full: bool) {
        self.prune_proto_default_descriptors(full);
        let (heap, meta) = (&self.heap, &mut self.atom.meta_hooks);
        if meta.side_descriptors.is_empty()
            && meta.young_side_owners.is_empty()
            && meta.old_to_young_side_descriptors.is_empty()
        {
            return;
        }
        if full {
            meta.side_descriptors.retain(|&owner, _| heap.is_live(owner));
            meta.young_side_owners.retain(|&owner| {
                heap.is_live(owner) && !heap.is_old(owner) && meta.side_descriptors.contains_key(&owner)
            });
        } else {
            self.prune_minor_young_side_owners();
        }
        self.prune_old_to_young_side_descriptors();
    }

    fn prune_minor_young_side_owners(&mut self) {
        let (heap, meta) = (&self.heap, &mut self.atom.meta_hooks);
        let mut write = 0;
        for read in 0..meta.young_side_owners.len() {
            let owner = meta.young_side_owners[read];
            if !heap.is_live(owner) {
                meta.side_descriptors.remove(&owner);
            } else if !heap.is_old(owner) {
                if meta.side_descriptors.contains_key(&owner) {
                    meta.young_side_owners[write] = owner;
                    write += 1;
                }
            } else if let Some(&desc) = meta.side_descriptors.get(&owner)
                && desc.heap_index().is_some()
                && !heap.is_old(desc)
                && !meta.old_to_young_side_descriptors.contains(&(owner, desc))
            {
                meta.old_to_young_side_descriptors.push((owner, desc));
            }
        }
        meta.young_side_owners.truncate(write);
    }

    /// Registers the hook property names for `MetaHook` dispatch.
    pub fn register_meta_hooks(&mut self, names: [&str; META_HOOK_COUNT]) {
        let atoms = std::array::from_fn(|i| self.intern_atom(names[i]));
        self.atom.meta_hooks.atoms = Some(Box::new(atoms));
        self.atom.meta_hooks.metatable_atom = Some(self.intern_atom("__metatable"));
        self.invalidate_field_caches();
    }

    #[inline]
    pub(in crate::vm) fn has_protected_metatable(&self, tbl: Value) -> bool {
        let Some(atom) = self.atom.meta_hooks.metatable_atom else {
            return false;
        };
        let Some(mt) = self.get_meta_descriptor(tbl) else {
            return false;
        };
        self.object_data(mt)
            .and_then(|d| {
                let slot = self.shape_slot(d.shape(), atom)?;
                self.slot_data_value(d, slot)
            })
            .is_some_and(|v| !v.is_undefined() && !v.is_null())
    }

    /// Returns the registered atom for `hook`, if metadata hooks are enabled.
    #[inline]
    pub(in crate::vm) fn meta_hook_atom(&self, hook: MetaHook) -> Option<Atom> {
        self.atom
            .meta_hooks
            .atoms
            .as_deref()
            .map(|atoms| atoms[hook.index()])
    }

    /// Reports whether `atom` names `MetaHook::Index`, `MetaHook::NewIndex`, or `MetaHook::Eq`.
    #[inline]
    pub fn is_meta_hook_write_atom(&self, atom: Atom) -> bool {
        self.atom.meta_hooks.atoms.as_deref().is_some_and(|atoms| {
            atoms[MetaHook::Index.index()] == atom
                || atoms[MetaHook::NewIndex.index()] == atom
                || atoms[MetaHook::Eq.index()] == atom
        })
    }

    /// Reports whether any descriptor with `MetaHook::NewIndex` has been attached or written.
    #[inline(always)]
    pub fn meta_newindex_installed(&self) -> bool {
        self.atom.meta_hooks.newindex_installed
    }

    /// Reports whether any prototype shape changed after a typed `nil` assignment was retained.
    #[inline(always)]
    pub fn proto_mutated_after_nil(&self) -> bool {
        self.atom.meta_hooks.proto_mutated_after_nil
            || matches!(
                self.atom.meta_hooks.nil_retained_proto_epoch,
                Some(epoch) if self.heap.prototype_shape_mutations() != epoch
            )
    }

    /// Reports whether an object admits a cached property add transition under current hook state.
    #[inline(always)]
    pub(in crate::vm) fn object_admits_cached_add(&self, data: &Object) -> bool {
        data.admits_cached_add()
            && !(self.atom.meta_hooks.newindex_installed && data.has_meta_descriptor())
    }

    #[inline(always)]
    pub(in crate::vm) fn is_prototype_atom(&self, atom: Atom) -> bool {
        atom_bit(&self.atom.meta_hooks.prototype_atoms, atom)
    }

    pub(in crate::vm) fn mark_prototype_atom(&mut self, atom: Atom) {
        set_atom_bit(&mut self.atom.meta_hooks.prototype_atoms, atom);
    }

    #[inline(always)]
    pub(in crate::vm) fn is_nil_retained_atom(&self, atom: Atom) -> bool {
        atom_bit(&self.atom.meta_hooks.nil_retained_atoms, atom)
    }

    pub(in crate::vm) fn mark_prototype_shape_atoms(&mut self, proto: Value) -> bool {
        let mut shadows_nil = false;
        let mut current = proto;
        for _ in 0..MAX_META_CHAIN {
            let Some(data) = self.object_data(current) else {
                break;
            };
            let (shape, next) = (data.shape(), data.proto());
            let len = self.shape_lookup_index(shape).entries.len();
            for idx in 0..len {
                let (prop_key, slot) = self.shape_lookup_index(shape).entries[idx];
                if let PropertyKey::String(atom) = prop_key
                    && slot != super::shape_lookup::VACANT_SLOT
                {
                    self.mark_prototype_atom(atom);
                    shadows_nil |= self.is_nil_retained_atom(atom);
                }
            }
            if next.is_null() {
                break;
            }
            current = next;
        }
        shadows_nil
    }

    /// Invalidates cached assumptions when a descriptor's `Index` or `NewIndex` hook changes.
    #[inline]
    pub(in crate::vm) fn note_meta_descriptor_write(&mut self, object: Value, key: PropertyKey) {
        let Some(atoms) = self.atom.meta_hooks.atoms.as_deref() else {
            return;
        };
        if !self.object_data(object).is_some_and(Object::is_meta_descriptor) {
            return;
        }
        let index = PropertyKey::string(atoms[MetaHook::Index.index()]);
        let new_index = PropertyKey::string(atoms[MetaHook::NewIndex.index()]);
        let eq = PropertyKey::string(atoms[MetaHook::Eq.index()]);
        if key == index || key == new_index {
            self.object_data_mut(object)
                .expect("descriptor checked as object")
                .drop_descriptor_hooks();
        }
        if key == index {
            self.note_primitive_meta_index_write(object);
            self.record_meta_index_mutation();
        } else if key == new_index {
            self.record_meta_newindex_installed();
        } else if key == eq {
            self.atom.meta_hooks.eq_installed = true;
        }
    }

    #[cold]
    #[inline(never)]
    fn clear_meta_assumptions(&mut self) {
        self.invalidate_field_caches();
        self.invalidate_method_caches();
        self.proof.symbol_load.clear();
        self.programs.clear_field_hints();
    }

    #[cold]
    #[inline(never)]
    fn record_meta_index_mutation(&mut self) {
        self.atom.meta_hooks.index_mutated = true;
        if self.atom.meta_hooks.nil_retained_proto_epoch.is_some() {
            self.atom.meta_hooks.proto_mutated_after_nil = true;
        }
        self.clear_meta_assumptions();
    }

    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn record_meta_newindex_installed(&mut self) {
        self.atom.meta_hooks.newindex_installed = true;
        self.clear_meta_assumptions();
    }

    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn note_prototype_mutation_after_nil(&mut self) {
        self.atom.meta_hooks.proto_mutated_after_nil = true;
        self.clear_meta_assumptions();
    }

    /// The prototype-shape count before an add of `key`, which `sync_prototype_nil_invalidation`
    /// takes after it.
    #[inline(always)]
    pub(in crate::vm) fn prototype_mutations_before_add(&self) -> u64 {
        self.heap.prototype_shape_mutations()
    }

    /// Synchronizes lazy prototype-shape mutation invalidation after an add of `key`, which found
    /// the prototype-shape count at `before`. Where that add is the only prototype change since
    /// the baseline, the hazard is that one atom: a prototype gaining an atom no retained `nil`
    /// names moves the baseline; any other change latches. Every atom a prototype gains is named a
    /// prototype's, for the store gate.
    #[inline(always)]
    pub(in crate::vm) fn sync_prototype_nil_invalidation(&mut self, key: PropertyKey, before: u64) {
        let now = self.heap.prototype_shape_mutations();
        if now == before {
            return;
        }
        self.settle_prototype_add(key, before, now);
    }

    #[cold]
    #[inline(never)]
    fn settle_prototype_add(&mut self, key: PropertyKey, before: u64, now: u64) {
        if let PropertyKey::String(atom) = key {
            self.mark_prototype_atom(atom);
        }
        let Some(epoch) = self.atom.meta_hooks.nil_retained_proto_epoch else {
            return;
        };
        if self.atom.meta_hooks.proto_mutated_after_nil || now == epoch {
            return;
        }
        let shadowed = match key {
            PropertyKey::String(atom) => atom_bit(&self.atom.meta_hooks.nil_retained_atoms, atom),
            _ => false,
        };
        if before != epoch || now != before.wrapping_add(1) || shadowed {
            self.note_prototype_mutation_after_nil();
            return;
        }
        self.atom.meta_hooks.nil_retained_proto_epoch = Some(now);
    }

    #[inline]
    pub(in crate::vm) fn note_nil_retained_on_object(&mut self, receiver: Value, atom: Atom) {
        if !self
            .object_data(receiver)
            .is_some_and(|data| data.has_meta_descriptor() && !data.proto().is_null())
        {
            return;
        }
        set_atom_bit(&mut self.atom.meta_hooks.nil_retained_atoms, atom);
        if self.atom.meta_hooks.nil_retained_proto_epoch.is_none() {
            self.atom.meta_hooks.nil_retained_proto_epoch =
                Some(self.heap.prototype_shape_mutations());
        }
    }

    #[inline]
    pub(in crate::vm) fn typed_undefined_store_needs_general(
        &self,
        receiver: Value,
        atom: Atom,
    ) -> bool {
        if self.atom.meta_hooks.newindex_installed
            || self.atom.meta_hooks.index_mutated
            || self.proto_mutated_after_nil()
        {
            return true;
        }
        let Some(data) = self.object_data(receiver) else {
            return true;
        };
        data.was_used_as_prototype()
            || (data.has_meta_descriptor()
                && (data.proto().is_null()
                    || (self.is_prototype_atom(atom)
                        && self.prototype_chain_defines_atom(receiver, atom))))
    }

    /// Reports whether a typed-value store to `atom` of `value` must use the general path.
    #[inline(always)]
    pub fn typed_store_needs_general(
        &mut self,
        receiver: Value,
        atom: Atom,
        value: Value,
        is_add_site: bool,
    ) -> bool {
        if self.is_meta_hook_write_atom(atom) || self.atom.meta_hooks.newindex_installed {
            return true;
        }
        if !value.is_undefined() {
            return false;
        }
        if is_add_site || self.typed_undefined_store_needs_general(receiver, atom) {
            return true;
        }
        self.note_nil_retained_on_object(receiver, atom);
        false
    }

    /// Returns the metadata descriptor attached to `value`, or its primitive prototype if set.
    #[inline]
    pub(crate) fn get_meta_descriptor(&self, value: Value) -> Option<Value> {
        let Some(data) = self.object_data(value) else {
            return self.primitive_meta_descriptor(value);
        };
        if !data.has_meta_descriptor() {
            return None;
        }
        if !self.atom.meta_hooks.side_descriptors.is_empty()
            && let Some(&descriptor) = self.atom.meta_hooks.side_descriptors.get(&value)
        {
            return Some(descriptor);
        }
        let proto = data.proto();
        if !proto.is_null()
            && let Some(&descriptor) = self.atom.meta_hooks.proto_default_descriptors.get(&proto)
        {
            return Some(descriptor);
        }
        Some(proto)
    }

    /// Reads raw hook `hook` directly from `value`'s metadata descriptor shape without prototype walks.
    #[inline]
    pub(in crate::vm) fn raw_meta_hook(&self, value: Value, hook: MetaHook) -> Option<Value> {
        let atom = self.meta_hook_atom(hook)?;
        let meta = self.get_meta_descriptor(value)?;
        let data = self.object_data(meta)?;
        let slot = self.shape_slot(data.shape(), atom)?;
        self.slot_data_value(data, slot)
    }

    /// Reports whether an absent own slot on `data` must fall back to `MetaHook::Index`.
    #[inline]
    pub(in crate::vm) fn needs_meta_index_fallback(&self, data: &Object) -> bool {
        data.has_meta_descriptor() && (self.atom.meta_hooks.index_mutated || data.proto().is_null())
    }
}

/// Whether `atom`'s bit is set in an atom-indexed bitset.
#[inline(always)]
fn atom_bit(bits: &[u64], atom: Atom) -> bool {
    let idx = atom as usize;
    bits.get(idx / u64::BITS as usize)
        .is_some_and(|word| word & (1u64 << (idx % u64::BITS as usize)) != 0)
}

fn set_atom_bit(bits: &mut Vec<u64>, atom: Atom) {
    let idx = atom as usize;
    let word = idx / u64::BITS as usize;
    if bits.len() <= word {
        bits.resize(word + 1, 0);
    }
    bits[word] |= 1u64 << (idx % u64::BITS as usize);
}
