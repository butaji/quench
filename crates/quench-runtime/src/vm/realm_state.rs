//! Realm records: intrinsics, the global lexical state, and the realm-following fields parked while another realm runs.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveIterator {
    pub iterator: u16,
    pub done: u16,
}

/// A realm's global lexical bindings in insertion order. A binding is never removed while its
/// realm is active, so its index names it until the realm switches, and a read that holds the
/// index and name (`lane_load_root_lexical`) needs no lookup. A read by name finds the index in a
/// table indexed by atom.
#[derive(Default)]
pub struct GlobalLexicalBindings {
    atoms: Vec<Atom>,
    values: Vec<Value>,
    positions: crate::dense_map::DenseMap<usize>,
}

impl GlobalLexicalBindings {
    pub fn len(&self) -> usize {
        self.atoms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }

    /// The insertion index of `atom`'s binding.
    #[inline]
    pub fn get_index_of(&self, atom: &Atom) -> Option<usize> {
        self.positions.get(atom).copied()
    }

    #[inline]
    pub fn get(&self, atom: &Atom) -> Option<&Value> {
        self.get_index_of(atom).map(|index| &self.values[index])
    }

    /// `atom`'s binding with its insertion index.
    pub fn get_full(&self, atom: &Atom) -> Option<(usize, &Atom, &Value)> {
        self.get_index_of(atom)
            .map(|index| (index, &self.atoms[index], &self.values[index]))
    }

    pub fn contains_key(&self, atom: &Atom) -> bool {
        self.positions.contains_key(atom)
    }

    /// The binding at insertion index `index`.
    #[inline]
    pub fn get_index(&self, index: usize) -> Option<(&Atom, &Value)> {
        Some((self.atoms.get(index)?, &self.values[index]))
    }

    pub fn get_index_mut(&mut self, index: usize) -> Option<(&Atom, &mut Value)> {
        Some((self.atoms.get(index)?, &mut self.values[index]))
    }

    /// Binds `atom` to `value`, keeping its insertion index where it is bound; the value it replaced.
    pub fn insert(&mut self, atom: Atom, value: Value) -> Option<Value> {
        match self.get_index_of(&atom) {
            Some(index) => Some(std::mem::replace(&mut self.values[index], value)),
            None => {
                self.positions.insert(atom, self.atoms.len());
                self.atoms.push(atom);
                self.values.push(value);
                None
            }
        }
    }

    pub fn clear(&mut self) {
        self.atoms.clear();
        self.values.clear();
        self.positions.clear();
    }

    /// The bound values, in insertion order.
    pub fn values(&self) -> std::slice::Iter<'_, Value> {
        self.values.iter()
    }
}

impl crate::snapshot::Snap for GlobalLexicalBindings {
    fn snap(&self, writer: &mut crate::snapshot::Writer) -> crate::snapshot::SnapshotResult<()> {
        writer.len(self.len());
        self.atoms
            .iter()
            .zip(&self.values)
            .try_for_each(|(atom, value)| {
                crate::snapshot::Snap::snap(atom, writer)?;
                crate::snapshot::Snap::snap(value, writer)
            })
    }
    fn unsnap(reader: &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<Self> {
        let mut bindings = Self::default();
        for _ in 0..reader.len()? {
            let atom = crate::snapshot::Snap::unsnap(reader)?;
            bindings.insert(atom, crate::snapshot::Snap::unsnap(reader)?);
        }
        Ok(bindings)
    }
}

#[quench_macros::test_visible]
pub struct Realm {
    pub globals: Value,
    /// Every global lexical name of the realm, including every bound one
    /// (`Realm::bind_global_lexical`), so it alone answers whether a name is one: a test every
    /// global name load makes (`name_row`).
    pub(in crate::vm) global_lexical_declarations: AtomSet,
    pub global_lexical_bindings: GlobalLexicalBindings,
    pub(in crate::vm) immutable_global_lexical_bindings: AtomSet,
    /// Every inactive realm's global lexical state, keyed by its global, except the realm
    /// last switched away from, which `parked` holds.
    pub(in crate::vm) global_lexical_states: FxHashMap<Value, GlobalLexicalState>,
    /// The realm last switched away from, so switching back to it, which jobs and calls
    /// across two realms do on every turn, moves its state without hashing.
    pub(in crate::vm) parked: Option<ParkedRealm>,
    pub intrinsics: RealmIntrinsics,
    pub jobs: std::collections::VecDeque<PendingJob>,
    pub(in crate::vm) template_objects: FxHashMap<(ProgramId, u32, u32), Value>,
    pub promise: PromiseRuntime,
}

impl Realm {
    /// Binds global lexical `atom` to `value`, declaring a name bound for the first time;
    /// whether that declared it.
    #[must_use]
    pub(in crate::vm) fn bind_global_lexical(&mut self, atom: Atom, value: Value) -> bool {
        self.global_lexical_bindings.insert(atom, value).is_none()
            && self.global_lexical_declarations.insert(atom)
    }

    /// Whether a global lexical declaration of `atom` shadows the global object's property in
    /// this or any inactive realm.
    pub(in crate::vm) fn shadows_global_name(&self, atom: Atom) -> bool {
        self.global_lexical_declarations.contains(&atom)
            || self
                .parked
                .as_ref()
                .is_some_and(|parked| parked.state.declarations.contains(&atom))
            || self
                .global_lexical_states
                .values()
                .any(|state| state.declarations.contains(&atom))
    }
}

#[quench_macros::test_visible]
#[derive(Default)]
pub struct RealmIntrinsics {
    pub(in crate::vm) arguments_objects: FxHashMap<(Value, bool), ArgumentsObjectTemplate>,
    pub(in crate::vm) iterator_prototypes: realm_table::RealmTable<IteratorRealmPrototypes>,
    pub builtin_prototypes: FxHashMap<(Value, Native), Value>,
    /// Original per-realm constructors for function factory allocations.
    pub(in crate::vm) function_constructors: FxHashMap<(Value, Native), Value>,
    pub(in crate::vm) promise_constructors: realm_table::RealmTable<Value>,
    pub(in crate::vm) error_intrinsics: realm_table::RealmTable<ErrorRealmIntrinsics>,
    pub(in crate::vm) regexp_intrinsics: realm_table::RealmTable<regexp::RegExpIntrinsics>,
    pub intl_number_format_constructors: FxHashMap<Value, Value>,
    pub intl_number_format_prototypes: FxHashMap<Value, Value>,
    pub intl_number_format_fallback_symbols: FxHashMap<Value, Value>,
    pub intl_collator_constructors: FxHashMap<Value, Value>,
    pub intl_collator_prototypes: FxHashMap<Value, Value>,
    pub intl_plural_rules_prototypes: FxHashMap<Value, Value>,
    pub intl_datetime_format_constructors: FxHashMap<Value, Value>,
    pub intl_datetime_format_prototypes: FxHashMap<Value, Value>,
    pub intl_datetime_format_fallback_symbols: FxHashMap<Value, Value>,
    pub intl_display_names_constructors: FxHashMap<Value, Value>,
    pub intl_display_names_prototypes: FxHashMap<Value, Value>,
    pub intl_duration_format_constructors: FxHashMap<Value, Value>,
    pub intl_duration_format_prototypes: FxHashMap<Value, Value>,
    pub intl_list_format_constructors: FxHashMap<Value, Value>,
    pub intl_list_format_prototypes: FxHashMap<Value, Value>,
    pub intl_relative_time_format_prototypes: FxHashMap<Value, Value>,
    pub intl_segmenter_prototypes: FxHashMap<Value, Value>,
    pub intl_segment_iterator_prototypes: FxHashMap<Value, Value>,
    pub intl_segments_prototypes: FxHashMap<Value, Value>,
    pub intl_locale_prototypes: FxHashMap<Value, Value>,
}

#[derive(Clone, Copy)]
pub(in crate::vm) struct ErrorRealmIntrinsics {
    pub(in crate::vm) host_formatter: Option<Value>,
    pub(in crate::vm) constructor: Value,
    pub(in crate::vm) stack_getter: Value,
    pub(in crate::vm) stack_setter: Value,
    pub(in crate::vm) call_site_constructor: Value,
    pub(in crate::vm) call_site_prototype: Value,
}

#[derive(Clone, Copy)]
pub(in crate::vm) struct ArgumentsObjectTemplate {
    pub(in crate::vm) anchor: Value,
    pub(in crate::vm) length_slot: usize,
    pub(in crate::vm) callee_slot: usize,
    pub(in crate::vm) iterator_slot: usize,
}

pub(in crate::vm) const ARGUMENTS_OBJECT_PROPERTY_COUNT: usize = 3;

/// Where a private name is resolved: the running function and the environment its
/// lookup starts from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::vm) struct PrivateHomeKey {
    pub(in crate::vm) environment: Value,
    pub(in crate::vm) program: ProgramId,
    pub(in crate::vm) function: u32,
    pub(in crate::vm) name: Atom,
}

#[derive(Default)]
pub(in crate::vm) struct GlobalLexicalState {
    pub(in crate::vm) declarations: AtomSet,
    pub(in crate::vm) bindings: GlobalLexicalBindings,
    pub(in crate::vm) immutable_bindings: AtomSet,
}

/// An inactive realm with its global lexical state and the prototypes the realm-following
/// VM fields held while it was active (`REALM_FOLLOWING_PROTOTYPES`).
pub(in crate::vm) struct ParkedRealm {
    pub(in crate::vm) global: Value,
    pub(in crate::vm) state: GlobalLexicalState,
    pub(in crate::vm) prototypes: [Value; REALM_FOLLOWING_PROTOTYPES.len()],
    /// The realm's `%Promise%`, which `Vm::promise_constructor` held while it was active.
    pub(in crate::vm) promise_constructor: Value,
}

/// The natives whose prototypes VM fields follow from the active realm
/// (`Vm::realm_prototype_field`).
/// One `typeof` name per `bytecode::TYPEOF_NAMES` entry, indexed as `typeof_name_index` classifies values.
pub(in crate::vm) const TYPEOF_NAMES: usize = crate::bytecode::TYPEOF_NAMES.len();

/// Map, Set and RegExp follow too: their in-place paths and fuses test a receiver's prototype
/// against these fields, so a benchmark run in a fresh context realm missed every one.
pub(in crate::vm) const REALM_FOLLOWING_PROTOTYPES: [Native; 8] = [
    Native::Object,
    Native::Function,
    Native::Array,
    Native::String,
    Native::Promise,
    Native::Map,
    Native::Set,
    Native::RegExp,
];

#[quench_macros::test_visible]
#[derive(Clone, Copy)]
pub(in crate::vm) struct IteratorRealmPrototypes {
    pub(in crate::vm) helper: Value,
    pub(in crate::vm) wrapper: Value,
    pub(in crate::vm) generator: Value,
    pub(in crate::vm) async_generator: Value,
}
