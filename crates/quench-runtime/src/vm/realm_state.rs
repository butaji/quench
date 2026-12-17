//! Realm records: intrinsics, the global lexical state, and the realm-following fields parked while another realm runs.
//!
//! The global lexical state is written only in this module. Its fields are private here, so every write is a `Vm` method
//! below that notifies the code holding the realm's global cells, or a realm move that keeps each state with its realm.

use quench_rows::SlotIndex;

mod ephemerons;
pub(in crate::vm) use ephemerons::{
    for_each_error_intrinsic_edge, for_each_intl_edge, for_each_iterator_prototype_edge,
    for_each_regexp_intrinsic_edge,
};

use super::realm_switch::RealmPrototypes;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveIterator {
    pub iterator: Register,
    pub done: Register,
}

/// A realm's global lexical bindings in insertion order. A binding is never removed while its
/// realm is active, so its index names it until the realm switches, and a read that holds the
/// index and name needs no hash.
pub(in crate::vm) type GlobalLexicalBindings =
    indexmap::IndexMap<Atom, Value, rustc_hash::FxBuildHasher>;

/// One realm's global lexical state: the names it declared, its bindings, and which bindings are constants.
#[derive(Default)]
pub(in crate::vm) struct GlobalLexicalState {
    /// Every global lexical name of the realm, including every bound one
    /// (`Vm::bind_global_lexical`), so it alone answers whether a name is one: a test every
    /// global name load makes (`name_row`).
    declarations: AtomSet,
    bindings: GlobalLexicalBindings,
    immutable_bindings: crate::bitset::BitSet,
}

crate::snapshot::snap_struct!(GlobalLexicalState {
    declarations,
    bindings,
    immutable_bindings
});

/// An inactive realm with its global lexical state and the prototypes the realm-following
/// VM fields held while it was active (`RealmPrototypes`).
pub(in crate::vm) struct ParkedRealm {
    global: Value,
    state: GlobalLexicalState,
    pub(in crate::vm) prototypes: RealmPrototypes,
    /// The realm's `%Promise%`, which `Vm::promise_constructor` held while it was active.
    pub(in crate::vm) promise_constructor: Value,
}

crate::snapshot::snap_struct!(ParkedRealm {
    global,
    state,
    prototypes,
    promise_constructor
});

impl ParkedRealm {
    pub(in crate::vm) fn new(
        global: Value,
        state: GlobalLexicalState,
        prototypes: RealmPrototypes,
        promise_constructor: Value,
    ) -> Self {
        Self {
            global,
            state,
            prototypes,
            promise_constructor,
        }
    }

    pub(in crate::vm) fn global(&self) -> Value {
        self.global
    }

    pub(in crate::vm) fn into_state(self) -> GlobalLexicalState {
        self.state
    }
}

pub struct Realm {
    pub globals: Value,
    /// The active realm's global lexical state, which `swap_realm_global` moves with the realm.
    lexical: GlobalLexicalState,
    /// Every inactive realm's global lexical state, keyed by its global, except the realm
    /// last switched away from, which `parked` holds.
    global_lexical_states: FxHashMap<Value, GlobalLexicalState>,
    /// The realm last switched away from, so switching back to it, which jobs and calls
    /// across two realms do on every turn, moves its state without hashing.
    parked: Option<ParkedRealm>,
    pub intrinsics: RealmIntrinsics,
    pub jobs: std::collections::VecDeque<PendingJob>,
    pub(in crate::vm) template_objects: crate::dense_map::FlatMap<(ProgramId, u32, u32), Value>,
    pub promise: PromiseRuntime,
}

impl Realm {
    /// A realm with no globals, bindings or intrinsics installed yet.
    pub(in crate::vm) fn empty() -> Self {
        Self {
            globals: Value::NULL,
            lexical: GlobalLexicalState::default(),
            global_lexical_states: FxHashMap::default(),
            parked: None,
            intrinsics: RealmIntrinsics::default(),
            jobs: std::collections::VecDeque::new(),
            template_objects: crate::dense_map::FlatMap::new(),
            promise: Default::default(),
        }
    }

    /// Whether `atom` is a global lexical name of the active realm, bound or not.
    pub fn declares(&self, atom: Atom) -> bool {
        self.lexical.declarations.contains(&atom)
    }

    /// The value of the active realm's global lexical binding `atom`, if it is bound.
    pub fn binding(&self, atom: Atom) -> Option<Value> {
        self.lexical.bindings.get(&atom).copied()
    }

    pub fn has_binding(&self, atom: Atom) -> bool {
        self.lexical.bindings.contains_key(&atom)
    }

    pub fn binding_index(&self, atom: Atom) -> Option<usize> {
        self.lexical.bindings.get_index_of(&atom)
    }

    /// The name and the word of the binding at `index`; the word keeps its address until a
    /// declaration moves it (`Vm::global_lexical_slot`).
    pub fn binding_at(&self, index: usize) -> Option<(Atom, &Value)> {
        self.lexical
            .bindings
            .get_index(index)
            .map(|(atom, value)| (*atom, value))
    }

    pub fn is_immutable(&self, atom: Atom) -> bool {
        self.lexical.immutable_bindings.contains(atom.index())
    }

    pub(in crate::vm) fn lexical(&self) -> &GlobalLexicalState {
        &self.lexical
    }

    pub(in crate::vm) fn inactive_states(&self) -> &FxHashMap<Value, GlobalLexicalState> {
        &self.global_lexical_states
    }

    pub(in crate::vm) fn parked(&self) -> &Option<ParkedRealm> {
        &self.parked
    }

    /// Whether `global` is the global object of a realm that is not active, parked or not.
    pub(in crate::vm) fn holds_inactive_global(&self, global: Value) -> bool {
        self.global_lexical_states.contains_key(&global)
            || self
                .parked
                .as_ref()
                .is_some_and(|parked| parked.global == global)
    }

    /// Whether a global lexical declaration of `atom` shadows the global object's property in
    /// this or any inactive realm.
    pub(in crate::vm) fn shadows_global_name(&self, atom: Atom) -> bool {
        self.lexical.declarations.contains(&atom)
            || self
                .parked
                .as_ref()
                .is_some_and(|parked| parked.state.declarations.contains(&atom))
            || self
                .global_lexical_states
                .values()
                .any(|state| state.declarations.contains(&atom))
    }

    /// The bindings of the active realm and of the parked/inactive main realm; inactive
    /// secondary realms are rooted ephemeron-style via `OwnedRoots`.
    pub(in crate::vm) fn push_global_lexical_roots(
        &self,
        main_realm: Value,
        roots: &mut Vec<Value>,
    ) {
        roots.extend(self.lexical.bindings.values().copied());
        let inactive = self
            .global_lexical_states
            .iter()
            .map(|(global, state)| (*global, state));
        let parked = self
            .parked
            .iter()
            .map(|parked| (parked.global, &parked.state));
        for (global, state) in inactive.chain(parked) {
            if !self.is_secondary_inactive(global, main_realm) {
                roots.push(global);
                roots.extend(state.bindings.values().copied());
            }
        }
    }

    /// The globals of every realm whose global lexical state the VM holds.
    fn held_globals(&self) -> Vec<Value> {
        std::iter::once(self.globals)
            .chain(self.global_lexical_states.keys().copied())
            .chain(self.parked.iter().map(ParkedRealm::global))
            .collect()
    }

    /// Clears every realm's global lexical state, which names the discarded heap.
    fn clear_global_lexical_state(&mut self) {
        self.lexical = GlobalLexicalState::default();
        self.global_lexical_states.clear();
        self.parked = None;
    }

    /// Binds `atom` to `value` in the active realm; whether it declared the name.
    fn insert_binding(&mut self, atom: Atom, value: Value) -> bool {
        self.lexical.bindings.insert(atom, value).is_none()
            && self.lexical.declarations.insert(atom)
    }

    /// Moves the active realm's global lexical state out, for the realm that is leaving.
    pub(in crate::vm) fn take_lexical(&mut self) -> GlobalLexicalState {
        std::mem::take(&mut self.lexical)
    }

    /// Makes `state` the active realm's global lexical state. A state moves with its realm, and
    /// the code holding one of its cells proves that realm active (`realm_offset`), which a switch
    /// changes, so no holder retires.
    pub(in crate::vm) fn install_lexical(&mut self, state: GlobalLexicalState) {
        self.lexical = state;
    }

    pub(in crate::vm) fn store_inactive(&mut self, global: Value, state: GlobalLexicalState) {
        self.global_lexical_states.insert(global, state);
    }

    pub(in crate::vm) fn take_inactive(&mut self, global: Value) -> Option<GlobalLexicalState> {
        self.global_lexical_states.remove(&global)
    }

    pub(in crate::vm) fn replace_parked(&mut self, leaving: ParkedRealm) -> Option<ParkedRealm> {
        self.parked.replace(leaving)
    }

    pub(in crate::vm) fn parked_of_mut(&mut self, global: Value) -> Option<&mut ParkedRealm> {
        self.parked
            .as_mut()
            .filter(|parked| parked.global == global)
    }

    pub(in crate::vm) fn restore_lexical_state(
        &mut self,
        lexical: GlobalLexicalState,
        inactive: FxHashMap<Value, GlobalLexicalState>,
        parked: Option<ParkedRealm>,
    ) {
        self.lexical = lexical;
        self.global_lexical_states = inactive;
        self.parked = parked;
    }
}

impl Vm {
    /// Declares the lexical names of a script or module, of which `immutable` ones are constants;
    /// a declared name notes the realm's global names (`note_global_lexical_names`).
    pub(in crate::vm) fn declare_global_lexicals(&mut self, lexical: &[Atom], immutable: &[Atom]) {
        let declared = lexical.iter().fold(false, |declared, &atom| {
            self.realm.lexical.declarations.insert(atom) | declared
        });
        if declared {
            self.note_global_lexical_names();
        }
        for &atom in immutable.iter().filter(|atom| lexical.contains(atom)) {
            self.realm
                .lexical
                .immutable_bindings
                .insert_growing(atom.index());
        }
    }

    /// Binds global lexical `atom` to `value` in the active realm, noting a name it declared
    /// for the first time (`note_global_lexical_names`), a record that grew (a declared name's
    /// binding retained: the words code reads live may have moved, `LexicalSlot`) and an assignment
    /// to an initialized binding, which retires the code holding its value.
    pub(in crate::vm) fn bind_global_lexical(&mut self, atom: Atom, value: Value) {
        let assigned = self
            .realm
            .lexical
            .bindings
            .get_full(&atom)
            .filter(|(_, _, held)| !held.is_deleted())
            .map(|(index, _, _)| index);
        let retained = self.realm.lexical.bindings.len();
        if self.realm.insert_binding(atom, value) {
            self.note_global_lexical_names();
        } else if self.realm.lexical.bindings.len() != retained {
            self.note_global_shadowing();
        }
        if let Some(index) = assigned {
            self.note_global_lexical_write(index);
        }
    }

    /// Assigns `value` to the active realm's initialized global lexical binding at `index`, which
    /// `global_lexical_store_at` has proved is mutable and holds an initialized value of the name.
    pub(in crate::vm) fn assign_global_lexical_at(&mut self, index: usize, value: Value) {
        if let Some((_, word)) = self.realm.lexical.bindings.get_index_mut(index) {
            *word = value;
        }
        self.note_global_lexical_write(index);
    }

    /// The code holding the value of the active realm's global lexical binding at `index` retires:
    /// an assignment to an initialized binding (`bind_global_lexical`, `assign_global_lexical_at`).
    /// The write is noted whether or not code read the global scope yet (`Object::note_global_binding_write`).
    fn note_global_lexical_write(&mut self, index: usize) {
        if let Ok(index) = u32::try_from(index)
            && let Some(mut globals) = self.heap.object_mutation(self.realm.globals)
        {
            globals.note_global_binding_write(index);
        }
    }

    /// Discards every realm's global lexical state before the heap reset that discards their
    /// global objects: the code that read their cells retires (`heap::note_global_reset`).
    pub(in crate::vm) fn discard_global_lexical_state(&mut self) {
        let tables: Vec<u32> = self
            .realm
            .held_globals()
            .into_iter()
            .filter_map(|global| self.heap.object(global)?.global_values(self.heap.extras_arena()))
            .collect();
        for table in tables {
            crate::heap::note_global_reset(table);
        }
        self.realm.clear_global_lexical_state();
    }
}

/// One `typeof` name per `bytecode::TYPEOF_NAMES` entry, indexed as `kind_typeof_index` classifies values.
pub(in crate::vm) const TYPEOF_NAMES: usize = crate::bytecode::TYPEOF_NAMES.len();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum IntlIntrinsic {
    NumberFormatConstructor,
    NumberFormatPrototype,
    NumberFormatFallbackSymbol,
    CollatorConstructor,
    CollatorPrototype,
    PluralRulesPrototype,
    DateTimeFormatConstructor,
    DateTimeFormatPrototype,
    DateTimeFormatFallbackSymbol,
    DisplayNamesConstructor,
    DisplayNamesPrototype,
    DurationFormatConstructor,
    DurationFormatPrototype,
    ListFormatConstructor,
    ListFormatPrototype,
    RelativeTimeFormatPrototype,
    SegmenterPrototype,
    SegmentIteratorPrototype,
    SegmentsPrototype,
    LocalePrototype,
    /// The formatter `Intl.NumberFormat()` makes with no arguments, which `toLocaleString()` formats with.
    NumberFormatDefault,
}

impl IntlIntrinsic {
    pub const COUNT: usize = Self::NumberFormatDefault as usize + 1;
}

#[derive(Clone, Copy)]
pub struct IntlRealmIntrinsics(pub(in crate::vm) [Value; IntlIntrinsic::COUNT]);

impl Default for IntlRealmIntrinsics {
    fn default() -> Self {
        Self([Value::UNDEFINED; IntlIntrinsic::COUNT])
    }
}

impl IntlRealmIntrinsics {
    pub fn get(self, slot: IntlIntrinsic) -> Option<Value> {
        let value = self.0[slot as usize];
        (!value.is_undefined()).then_some(value)
    }

    pub fn set(&mut self, slot: IntlIntrinsic, value: Value) {
        self.0[slot as usize] = value;
    }

    pub fn values(&self) -> &[Value; IntlIntrinsic::COUNT] {
        &self.0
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
    pub(in crate::vm) intl: realm_table::RealmTable<IntlRealmIntrinsics>,
}

impl RealmIntrinsics {
    pub fn intl(&self, realm: Value, slot: IntlIntrinsic) -> Option<Value> {
        self.intl.get(&realm).and_then(|table| table.get(slot))
    }

    pub fn intl_required(
        &self,
        realm: Value,
        slot: IntlIntrinsic,
        name: &str,
    ) -> Result<Value, JsError> {
        self.intl(realm, slot)
            .ok_or_else(|| JsError(format!("{name} intrinsic is not installed").into()))
    }

    pub fn set_intl(&mut self, realm: Value, slot: IntlIntrinsic, value: Value) {
        if let Some(table) = self.intl.get_mut(&realm) {
            table.set(slot, value);
        } else {
            let mut table = IntlRealmIntrinsics::default();
            table.set(slot, value);
            self.intl.insert(realm, table);
        }
    }

    pub fn intl_realm_for(&self, slot: IntlIntrinsic, value: Value) -> Option<Value> {
        self.intl
            .iter()
            .find_map(|(&realm, table)| (table.get(slot) == Some(value)).then_some(realm))
    }
}

#[derive(Clone, Copy)]
pub(in crate::vm) struct ErrorRealmIntrinsics {
    pub(in crate::vm) host_formatter: Option<Value>,
    pub(in crate::vm) constructor: Value,
    pub(in crate::vm) stack_getter: Value,
    pub(in crate::vm) stack_setter: Value,
    pub(in crate::vm) call_sites: Option<CallSiteIntrinsics>,
}

/// Structured stack frames expose both objects together on their first read.
#[derive(Clone, Copy)]
pub(in crate::vm) struct CallSiteIntrinsics {
    pub(in crate::vm) constructor: Value,
    pub(in crate::vm) prototype: Value,
}

#[derive(Clone, Copy)]
pub(in crate::vm) struct ArgumentsObjectTemplate {
    pub(in crate::vm) anchor: Value,
    pub(in crate::vm) length_slot: SlotIndex,
    pub(in crate::vm) callee_slot: SlotIndex,
    pub(in crate::vm) iterator_slot: SlotIndex,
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

#[quench_macros::test_visible]
#[derive(Clone, Copy)]
pub(in crate::vm) struct IteratorRealmPrototypes {
    pub(in crate::vm) helper: Value,
    pub(in crate::vm) wrapper: Value,
    pub(in crate::vm) generator: Value,
    pub(in crate::vm) async_generator: Value,
}
