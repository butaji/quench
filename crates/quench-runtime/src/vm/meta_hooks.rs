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

/// Per-VM metadata hook atoms, mutation guard flag, and last deleted cursor hint.
#[derive(Debug, Default)]
pub(in crate::vm) struct MetaHookState {
    pub(in crate::vm) atoms: Option<Box<[Atom; META_HOOK_COUNT]>>,
    pub(in crate::vm) index_mutated: bool,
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

    /// Reports whether `atom` names the `MetaHook::Index` property when hooks are registered.
    #[inline]
    pub fn is_meta_index_atom(&self, atom: Atom) -> bool {
        self.atom
            .meta_hooks
            .atoms
            .as_deref()
            .is_some_and(|atoms| atoms[MetaHook::Index.index()] == atom)
    }

    /// Invalidates cached field/prototype assumptions when a descriptor's `MetaHook::Index` changes.
    #[inline]
    pub(in crate::vm) fn note_meta_descriptor_write(&mut self, object: Value, key: PropertyKey) {
        let Some(atoms) = self.atom.meta_hooks.atoms.as_deref() else {
            return;
        };
        if key != PropertyKey::string(atoms[MetaHook::Index.index()]) {
            return;
        }
        if self.object_data(object).is_some_and(Object::is_meta_descriptor) {
            self.record_meta_index_mutation();
        }
    }

    #[cold]
    #[inline(never)]
    fn record_meta_index_mutation(&mut self) {
        self.atom.meta_hooks.index_mutated = true;
        self.invalidate_field_caches();
        self.invalidate_method_caches();
        self.proof.symbol_load.clear();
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
