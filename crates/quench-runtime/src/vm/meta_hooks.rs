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

/// A set of atoms, one bit each.
#[derive(Debug, Default)]
pub(in crate::vm) struct AtomBits(Vec<u64>);

impl AtomBits {
    #[inline(always)]
    pub(in crate::vm) fn contains(&self, atom: Atom) -> bool {
        let idx = atom as usize;
        self.0
            .get(idx / u64::BITS as usize)
            .is_some_and(|bits| bits & (1u64 << (idx % u64::BITS as usize)) != 0)
    }

    pub(in crate::vm) fn insert(&mut self, atom: Atom) {
        let (idx, bits) = (atom as usize, u64::BITS as usize);
        if self.0.len() <= idx / bits {
            self.0.resize(idx / bits + 1, 0);
        }
        self.0[idx / bits] |= 1u64 << (idx % bits);
    }
}

/// Per-VM metadata hook atoms, mutation guard flags, prototype atoms, and last deleted cursor hint.
#[derive(Debug, Default)]
pub(in crate::vm) struct MetaHookState {
    pub(in crate::vm) atoms: Option<Box<[Atom; META_HOOK_COUNT]>>,
    pub(in crate::vm) index_mutated: bool,
    pub(in crate::vm) newindex_installed: bool,
    pub(in crate::vm) nil_retained_proto_epoch: Option<u64>,
    pub(in crate::vm) proto_mutated_after_nil: bool,
    pub(in crate::vm) prototype_atoms: AtomBits,
    /// The atoms some object holds a retained `nil` slot of (`note_nil_retained_on_object`):
    /// only a prototype that comes to hold one of them can make a retained slot shadow it.
    pub(in crate::vm) nil_retained_atoms: AtomBits,
    pub(in crate::vm) last_deleted_named: Option<(Value, Atom)>,
}

impl Vm {
    /// Registers the hook property names for `MetaHook` dispatch.
    pub fn register_meta_hooks(&mut self, names: [&str; META_HOOK_COUNT]) {
        let atoms = std::array::from_fn(|i| self.intern_atom(names[i]));
        self.atom.meta_hooks.atoms = Some(Box::new(atoms));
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

    /// Reports whether `atom` names `MetaHook::Index` or `MetaHook::NewIndex`.
    #[inline]
    pub fn is_meta_hook_write_atom(&self, atom: Atom) -> bool {
        self.atom.meta_hooks.atoms.as_deref().is_some_and(|atoms| {
            atoms[MetaHook::Index.index()] == atom || atoms[MetaHook::NewIndex.index()] == atom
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
        self.atom.meta_hooks.prototype_atoms.contains(atom)
    }

    pub(in crate::vm) fn mark_prototype_shape_atoms(&mut self, proto: Value) {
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
                    self.atom.meta_hooks.prototype_atoms.insert(atom);
                }
            }
            if next.is_null() {
                break;
            }
            current = next;
        }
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
        if key == PropertyKey::string(atoms[MetaHook::Index.index()]) {
            self.record_meta_index_mutation();
        } else if key == PropertyKey::string(atoms[MetaHook::NewIndex.index()]) {
            self.record_meta_newindex_installed();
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

    /// Synchronizes lazy prototype-shape mutation invalidation after retaining a `nil` slot.
    #[inline(always)]
    pub(in crate::vm) fn sync_prototype_nil_invalidation(&mut self) {
        if let Some(epoch) = self.atom.meta_hooks.nil_retained_proto_epoch
            && !self.atom.meta_hooks.proto_mutated_after_nil
            && self.heap.prototype_shape_mutations() != epoch
        {
            self.settle_prototype_mutation_after_nil(epoch);
        }
    }

    /// The prototype mutations since `epoch`: the one a prototype's new shape that holds no
    /// atom of a retained `nil` slot is no hazard (a method defined on a class after an
    /// instance cleared a field), and the epoch moves past it; any other mutation is.
    #[cold]
    #[inline(never)]
    fn settle_prototype_mutation_after_nil(&mut self, epoch: u64) {
        let mutations = self.heap.prototype_shape_mutations();
        let shape = self.heap.last_prototype_shape();
        let holds_retained = self.shape_lookup_index(shape).entries.iter().any(|&(key, _)| {
            matches!(key, PropertyKey::String(atom) if self.atom.meta_hooks.nil_retained_atoms.contains(atom))
        });
        if mutations == epoch.wrapping_add(1) && !holds_retained {
            self.atom.meta_hooks.nil_retained_proto_epoch = Some(mutations);
        } else {
            self.note_prototype_mutation_after_nil();
        }
    }

    #[inline]
    pub(in crate::vm) fn note_nil_retained_on_object(&mut self, receiver: Value, atom: Atom) {
        if self
            .object_data(receiver)
            .is_some_and(|data| data.has_meta_descriptor() && !data.proto().is_null())
        {
            self.atom.meta_hooks.nil_retained_atoms.insert(atom);
            if self.atom.meta_hooks.nil_retained_proto_epoch.is_none() {
                self.atom.meta_hooks.nil_retained_proto_epoch =
                    Some(self.heap.prototype_shape_mutations());
            }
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
        if let Some(data) = self.object_data(value) {
            return data.meta_descriptor();
        }
        if self.heap.is_string(value) && !self.proto.string.is_null() {
            return Some(self.proto.string);
        }
        let is_num = value.as_number().is_some()
            || matches!(self.heap.get(value), Some(Cell::ExactInt64(_)));
        if is_num && !self.proto.number.is_null() {
            return Some(self.proto.number);
        }
        None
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
