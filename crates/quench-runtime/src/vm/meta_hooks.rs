//! Frontend-agnostic metadata hooks, raw value-keyed operations, and sequence border queries.

use super::property_key::PropertyKey;
use super::specializations::{META_HOOKS, PROTOTYPE_AFTER_NIL};
use super::*;

/// A primitive kind whose prototype cell and metatable the VM holds (`Prototypes`).
#[derive(Clone, Copy)]
pub(in crate::vm) enum PrimitiveCell {
    String,
    Number,
}

mod descriptor;
mod invoke;
mod metatable_slot;
pub(in crate::vm) use metatable_slot::METATABLE_HOME;
mod raw_ops;
mod sequence;

/// Number of hook slots in `MetaHook`.
pub const META_HOOK_COUNT: usize = 26;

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
    Tostring = 22,
    Pairs = 23,
    Metatable = 24,
    Name = 25,
}

impl MetaHook {
    /// Every hook, in slot order.
    pub(crate) const ALL: [MetaHook; META_HOOK_COUNT] = [
        Self::Index,
        Self::NewIndex,
        Self::Call,
        Self::Add,
        Self::Sub,
        Self::Mul,
        Self::Div,
        Self::FloorDiv,
        Self::Mod,
        Self::Pow,
        Self::Neg,
        Self::BitAnd,
        Self::BitOr,
        Self::BitXor,
        Self::BitNot,
        Self::Shl,
        Self::Shr,
        Self::Concat,
        Self::Len,
        Self::Eq,
        Self::Lt,
        Self::Le,
        Self::Tostring,
        Self::Pairs,
        Self::Metatable,
        Self::Name,
    ];

    #[inline]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}

/// A set of `MetaHook`s, one bit per hook.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HookSet(u32);

impl HookSet {
    /// The set of `hook` alone.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn of(hook: MetaHook) -> Self {
        Self(1 << hook as u32)
    }

    /// Whether `hook` is in the set.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn contains(self, hook: MetaHook) -> bool {
        self.0 & (1 << hook as u32) != 0
    }

    /// The union of both sets.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// A shape edit may pack slots and erase the deleted key's position.
/// Keep names across the edit, never offsets into the old layout.
#[derive(Clone, Copy, Debug)]
pub(in crate::vm) struct DeletedName {
    pub(in crate::vm) holder: Value,
    key: Atom,
    successor: Option<Atom>,
}

/// Per-VM metadata hook atoms, mutation guard flags, prototype atoms, and last deleted cursor hint.
#[derive(Debug, Default)]
pub(in crate::vm) struct MetaHookState {
    pub(in crate::vm) atoms: Option<Box<[Atom; META_HOOK_COUNT]>>,
    pub(in crate::vm) index_mutated: bool,
    /// The hooks some metatable has held while attached: an edge fact, grown at an attachment
    /// (`attach_descriptor`) and at a write of a hook onto a metatable
    /// (`note_meta_descriptor_write`), never shrunk. A hook outside it needs no lookup.
    pub(in crate::vm) installed: HookSet,
    pub(in crate::vm) nil_retained_proto_epoch: Option<u64>,
    pub(in crate::vm) proto_mutated_after_nil: bool,
    pub(in crate::vm) prototype_atoms: Vec<u64>,
    /// Atoms some metatabled object holds as a retained `nil` slot: a prototype that gains one
    /// would be shadowed by it.
    pub(in crate::vm) nil_retained_atoms: Vec<u64>,
    pub(in crate::vm) last_deleted_named: Option<DeletedName>,
    /// The atom of the private names that hold a table's metatable and mark a metatable
    /// (`metatable_slot`), interned at the first attachment.
    pub(in crate::vm) metatable_atom: Option<Atom>,
    /// Attachments of a metatable to a fresh table, memoized by the two shapes they read
    /// (`Vm::attach_by_plan`), direct-mapped by `AttachPlan::index`.
    pub(in crate::vm) attach_plans: [Option<AttachPlan>; ATTACH_PLANS],
}

/// The attachment plans a VM keeps (`MetaHookState::attach_plans`).
pub(in crate::vm) const ATTACH_PLANS: usize = 16;

/// `setmetatable(t, m)` of a fresh table `t` (`Vm::fresh_table_shape`) of shape `from` to a
/// metatable `m` of shape `meta_from` whose only hook is a table `__index`, as the general
/// attachment made it once: `m` moved to `meta_to` (its mark, or none where it was marked
/// before), `t` to `to` (its metatable slot), and `t` took the table in `m`'s `index_slot` as its
/// prototype. Shapes never change meaning, so the plan holds while those shapes are the inputs;
/// it holds no value, so the collector never sees it. AWFY's `setmetatable(obj, {__index = C})`
/// makes a new metatable each time, all of one shape: keyed by shapes, every one repeats the plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) struct AttachPlan {
    pub(in crate::vm) from: quench_edge::ShapeId,
    pub(in crate::vm) meta_from: quench_edge::ShapeId,
    pub(in crate::vm) to: quench_edge::ShapeId,
    pub(in crate::vm) meta_to: quench_edge::ShapeId,
    pub(in crate::vm) index_slot: quench_rows::SlotIndex,
    /// The named data slots of `from` (`NIL_CANDIDATES` at most, else `None`): the only slots of
    /// `target` whose `nil` the attachment may retain or purge (`Vm::purge_by_plan`).
    pub(in crate::vm) nil_candidates: Option<([(u32, Atom); NIL_CANDIDATES], u8)>,
}

/// The named slots an attachment plan answers the retained-`nil` purge for (`AttachPlan`).
pub(in crate::vm) const NIL_CANDIDATES: usize = 4;

impl AttachPlan {
    /// The cache line of the plan for `from` and `meta_from`.
    pub(in crate::vm) fn index(from: quench_edge::ShapeId, meta_from: quench_edge::ShapeId) -> usize {
        (from.index() ^ meta_from.index().rotate_left(3)) % ATTACH_PLANS
    }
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn meta_newindex_installed(&self) -> bool {
        self.meta_hook_installed(MetaHook::NewIndex)
    }

    /// Whether some metatable has held `hook` while attached (`MetaHookState::installed`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn meta_hook_installed(&self, hook: MetaHook) -> bool {
        self.atom.meta_hooks.installed.contains(hook)
    }

    /// Whether `raw_meta_hook` can find `hook` on `value`: a table only when `hook` is installed;
    /// a primitive always, since its prototype metatable is not tracked by `installed`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn meta_hook_reachable(&self, hook: MetaHook, value: Value) -> bool {
        self.meta_hook_installed(hook) || self.object_data(value).is_none()
    }

    /// The hook `atom` names, if any.
    pub(in crate::vm) fn meta_hook_of_atom(&self, atom: Atom) -> Option<MetaHook> {
        let atoms = self.atom.meta_hooks.atoms.as_deref()?;
        let index = atoms.iter().position(|hook_atom| *hook_atom == atom)?;
        MetaHook::ALL.get(index).copied()
    }

    /// Reports whether any prototype shape changed after a typed `nil` assignment was retained.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn proto_mutated_after_nil(&self) -> bool {
        self.atom.meta_hooks.proto_mutated_after_nil
            || matches!(
                self.atom.meta_hooks.nil_retained_proto_epoch,
                Some(epoch) if self.heap.prototype_shape_mutations() != epoch
            )
    }

    /// A field read may trust a stored prototype only while both the descriptor's
    /// index and any retained nil slots still describe the chain. Resolve the
    /// receiver lazily so a direct site need not load its record twice.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn stale_field_chain<'a>(
        &self,
        receiver: impl FnOnce() -> Option<&'a Object>,
    ) -> bool {
        (self.atom.meta_hooks.index_mutated || self.proto_mutated_after_nil())
            && receiver().is_some_and(|data| self.has_metatable(data))
    }

    /// Reports whether an object admits a cached property add transition under current hook state.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn object_admits_cached_add(&self, data: &Object) -> bool {
        data.admits_cached_add(&self.heap.extras_arena) && !(self.meta_newindex_installed() && self.has_metatable(data))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn is_prototype_atom(&self, atom: Atom) -> bool {
        atom_bit(&self.atom.meta_hooks.prototype_atoms, atom)
    }

    pub(in crate::vm) fn mark_prototype_atom(&mut self, atom: Atom) {
        set_atom_bit(&mut self.atom.meta_hooks.prototype_atoms, atom);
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
                    self.mark_prototype_atom(atom);
                }
            }
            if next.is_null() {
                break;
            }
            current = next;
        }
    }

    /// A write of a hook onto a metatable: the hook joins the installed set, the metatable's
    /// derived hooks drop, and a write of `Index` or `NewIndex` drops the assumptions read from them.
    #[inline]
    pub(in crate::vm) fn note_meta_descriptor_write(&mut self, object: Value, key: PropertyKey) {
        if self.atom.meta_hooks.atoms.is_none()
            || !self
                .object_data(object)
                .is_some_and(|data| self.is_metatable(data))
        {
            return;
        }
        let PropertyKey::String(atom) = key else {
            return;
        };
        let Some(hook) = self.meta_hook_of_atom(atom) else {
            return;
        };
        self.heap
            .drop_object_descriptor_hooks(object)
            .expect("descriptor checked as object");
        if hook == MetaHook::Index {
            self.note_primitive_meta_index_write(object);
            self.record_meta_index_mutation();
        }
        self.record_meta_hooks_installed(HookSet::of(hook));
    }

    /// Retires what a meta assumption rested on: `dependency`'s specializations and the store sites' field hints.
    #[cold]
    #[inline(never)]
    fn clear_meta_assumptions(&mut self, dependency: quench_rows::Dep) {
        self.proof.symbol_load.clear();
        self.retire_dependency(dependency);
    }

    #[cold]
    #[inline(never)]
    fn record_meta_index_mutation(&mut self) {
        self.atom.meta_hooks.index_mutated = true;
        self.clear_meta_assumptions(META_HOOKS);
        if self.atom.meta_hooks.nil_retained_proto_epoch.is_some() {
            self.atom.meta_hooks.proto_mutated_after_nil = true;
            self.clear_meta_assumptions(PROTOTYPE_AFTER_NIL);
        }
    }

    /// Grows the installed set by `hooks`; a `NewIndex` among them drops the assumptions that
    /// stores see no hook.
    #[inline]
    pub(in crate::vm) fn record_meta_hooks_installed(&mut self, hooks: HookSet) {
        let state = &mut self.atom.meta_hooks;
        let grown = state.installed.union(hooks);
        if grown != state.installed {
            state.installed = grown;
            self.retire_meta_hooks();
        }
        if hooks.contains(MetaHook::NewIndex) {
            self.clear_meta_assumptions(META_HOOKS);
        }
    }

    /// The mutation edge of the installed-hooks fact: every specialization a hook's absence decided
    /// (`Global::MetaHooks`) retires in the one registry.
    #[cold]
    #[inline(never)]
    fn retire_meta_hooks(&mut self) {
        self.retire_dependency(META_HOOKS);
    }

    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn note_prototype_mutation_after_nil(&mut self) {
        self.atom.meta_hooks.proto_mutated_after_nil = true;
        self.clear_meta_assumptions(PROTOTYPE_AFTER_NIL);
    }

    /// The prototype-shape count before an add of `key`, which `sync_prototype_nil_invalidation`
    /// takes after it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn prototype_mutations_before_add(&self) -> u64 {
        self.heap.prototype_shape_mutations()
    }

    /// Synchronizes lazy prototype-shape mutation invalidation after the adds of `keys`, one
    /// change of the prototype-shape count (a run of adds publishes once), which found the
    /// count at `before`. Where that change is the only prototype change since the baseline,
    /// the hazard is those atoms: a prototype gaining atoms no retained `nil` names moves the
    /// baseline; any other change latches. Every atom a prototype gains is named a prototype's,
    /// for the store gate.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn sync_prototype_nil_invalidation(&mut self, keys: &[PropertyKey], before: u64) {
        let now = self.heap.prototype_shape_mutations();
        if now != before {
            for key in keys {
                if let PropertyKey::String(atom) = *key {
                    self.mark_prototype_atom(atom);
                }
            }
        }
        let Some(epoch) = self.atom.meta_hooks.nil_retained_proto_epoch else {
            return;
        };
        if self.atom.meta_hooks.proto_mutated_after_nil || now == epoch {
            return;
        }
        self.settle_prototype_add(keys, before == epoch && now == before.wrapping_add(1));
    }

    #[cold]
    #[inline(never)]
    fn settle_prototype_add(&mut self, keys: &[PropertyKey], only_these_adds: bool) {
        let shadowed = keys.iter().any(|key| match *key {
            PropertyKey::String(atom) => atom_bit(&self.atom.meta_hooks.nil_retained_atoms, atom),
            _ => false,
        });
        if !only_these_adds || shadowed {
            self.note_prototype_mutation_after_nil();
            return;
        }
        self.atom.meta_hooks.nil_retained_proto_epoch = Some(self.heap.prototype_shape_mutations());
    }

    #[inline]
    pub(in crate::vm) fn note_nil_retained_on_object(&mut self, receiver: Value, atom: Atom) {
        if !self
            .object_data(receiver)
            .is_some_and(|data| self.has_metatable(data) && !data.proto().is_null())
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
        if self.meta_newindex_installed()
            || self.atom.meta_hooks.index_mutated
            || self.proto_mutated_after_nil()
        {
            return true;
        }
        let Some(data) = self.object_data(receiver) else {
            return true;
        };
        self.heap.object_was_used_as_prototype(receiver)
            || (self.has_metatable(data)
                && (data.proto().is_null()
                    || (self.is_prototype_atom(atom)
                        && self.prototype_chain_defines_atom(receiver, atom))))
    }

    /// Reports whether a typed-value store to `atom` of `value` must use the general path.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn typed_store_needs_general(
        &mut self,
        receiver: Value,
        atom: Atom,
        value: Value,
        is_add_site: bool,
    ) -> bool {
        if self.is_meta_hook_write_atom(atom) || self.meta_newindex_installed() {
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
            return self.metatable_of(data);
        }
        if self.heap.is_string(value) && !self.proto.string_meta.is_null() {
            return Some(self.proto.string_meta);
        }
        let is_num = value.as_number().is_some()
            || matches!(self.heap.get(value), Some(Cell::ExactInt64(_)));
        if is_num && !self.proto.number_meta.is_null() {
            return Some(self.proto.number_meta);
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
        // A retained nil keeps its layout slot but no longer installs a hook.
        self.slot_data_value(data, slot).filter(|value| !value.is_undefined())
    }

    /// Reads `hook` from `value`'s descriptor when `meta_hook_reachable` admits a lookup.
    #[inline]
    pub(crate) fn meta_hook_value(&self, value: Value, hook: MetaHook) -> Option<Value> {
        if !self.meta_hook_reachable(hook, value) {
            return None;
        }
        self.raw_meta_hook(value, hook)
    }

    /// Reports whether an absent own slot on `data` must fall back to `MetaHook::Index`.
    #[inline]
    pub(in crate::vm) fn needs_meta_index_fallback(&self, data: &Object) -> bool {
        self.has_metatable(data) && (self.atom.meta_hooks.index_mutated || data.proto().is_null())
    }
}

/// Whether `atom`'s bit is set in an atom-indexed bitset.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn atom_bit(bits: &[u64], atom: Atom) -> bool {
    let idx = atom.index();
    bits.get(idx / u64::BITS as usize)
        .is_some_and(|word| word & (1u64 << (idx % u64::BITS as usize)) != 0)
}

fn set_atom_bit(bits: &mut Vec<u64>, atom: Atom) {
    let idx = atom.index();
    let word = idx / u64::BITS as usize;
    if bits.len() <= word {
        bits.resize(word + 1, 0);
    }
    bits[word] |= 1u64 << (idx % u64::BITS as usize);
}
