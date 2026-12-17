//! Lazy data properties: host-defined data properties whose values one initializer computes
//! when script first observes any of them, the way V8's lazy data properties let Node expose
//! its web globals without building them at startup.
//!
//! Until its group materializes, a lazy property is an accessor whose getter and setter are
//! one `Native::LazyDataProperty` function; that function's identity is the mark. Reading the
//! property materializes its group and returns the value, assignment replaces it with a data
//! property holding the assigned value, and the reflective operations (`[[GetOwnProperty]]`,
//! `[[DefineOwnProperty]]`) materialize it first, so script only ever observes a writable
//! data property at the position the host defined it.
//!
//! The initializer is host bootstrap code: it runs with the startup intrinsics in place and
//! defines the group's members, which materialization has first turned into writable
//! `undefined` data properties with their enumerable and configurable attributes.
//!
//! A member may instead be one the initializer defines itself, with its own attributes and
//! at its own position (`LazyMember::redefined`): materialization removes it before the
//! initializer runs, so a holder the initializer builds property by property (a prototype
//! a library fills in) ends up exactly as the library leaves it. Script's writes and deletes
//! of such a group's members materialize it first, as for watched members below.
//!
//! A binding may stand for a member that is still pending, such as a builtin module's ESM
//! export (Node's facades bind each export's value when the facade is created). The binding
//! then holds the member's accessor function, which script never observes otherwise
//! (`resolve_pending_binding` reads it as the member), and the member keeps a listener that
//! gives the binding the member's value when its group materializes. While a member has
//! listeners, script's writes and deletes materialize the group first, so the binding keeps
//! the value the member had, as Node's snapshot does.

use super::*;
use super::property_definition::DefinitionKey;
use crate::api::DescriptorFields;
use quench_stack::lazy::{Block, Holds, Phase, demand_held};

mod definition;
mod group_state;
mod materialization;
mod property_lookup;

/// The first member owns the group suffix. Every accessor has the same
/// member prefix, so lookup never has to distinguish the first from the rest.
#[repr(usize)]
enum GroupSlot {
    Holder = MemberSlot::COUNT,
    Initializer,
    State,
    /// Whether the initializer adds own keys beside the members (`Value::TRUE`), so the
    /// holder's key lists are complete only once the group has materialized.
    CompletesKeys,
    /// Whether script's writes and deletes of a pending member materialize the group first
    /// (`Value::TRUE`): some member is redefined by the initializer, or the group builds
    /// intrinsics natives read whatever script does to its globals (`Vm::define_lazy_builtin_namespace`).
    MaterializesOnWrite,
    /// How many members the group has. The first's key is its own; the others' follow the
    /// group's slots in definition order (`Vm::lazy_group_keys`), so the group, not a scan of
    /// its holder, names them.
    Members,
}

impl GroupSlot {
    const COUNT: usize = Self::Members as usize + 1;
}

/// The slots of one member's own environment.
#[repr(usize)]
enum MemberSlot {
    Group,
    Key,
    /// The bindings standing for the member while it is pending: an array of
    /// `listener, index` pairs, each called with `index` and the member's value when its
    /// group materializes (`UNDEFINED` while there are none).
    Listeners,
    /// `Value::TRUE` when the initializer defines the member itself
    /// (`LazyMember::redefined`).
    Redefined,
}

impl MemberSlot {
    const COUNT: usize = Self::Redefined as usize + 1;
}

/// One member of a lazy group: its key (a string or symbol), whether it is enumerable while
/// pending, and whether the initializer defines it itself rather than assigning the data
/// property materialization leaves in its place.
#[derive(Clone, Copy)]
pub(crate) struct LazyMember {
    pub(super) key: DefinitionKey,
    pub(crate) enumerable: bool,
    pub(crate) redefined: bool,
}

impl LazyMember {
    fn named(atom: Atom, enumerable: bool) -> Self {
        Self { key: DefinitionKey::Name(atom), enumerable, redefined: false }
    }

    fn slots(self, group: Value) -> [Value; MemberSlot::COUNT] {
        let mut slots = [Value::UNDEFINED; MemberSlot::COUNT];
        slots[MemberSlot::Group as usize] = group;
        slots[MemberSlot::Key as usize] = self.key.slot();
        slots[MemberSlot::Redefined as usize] = Value::boolean(self.redefined);
        slots
    }
}

/// A lazy member's pending descriptor: `accessor` as getter and setter, configurable.
fn lazy_member_record(member: &LazyMember, accessor: Value) -> DescriptorFields<Value> {
    DescriptorFields::<Value> {
        value: None,
        writable: None,
        enumerable: Some(member.enumerable),
        configurable: Some(true),
        get: Some(accessor),
        set: Some(accessor),
    }
}

/// A nonempty row specializes to one environment per exposed member.
/// The initializer stays pending until observation. Even if script replaces
/// the first accessor, any remaining member keeps the group alive.
struct LazyGroupRow<'a> {
    first: LazyMember,
    rest: &'a [LazyMember],
}

impl<'a> LazyGroupRow<'a> {
    fn of(members: &'a [LazyMember]) -> Option<Self> {
        let (&first, rest) = members.split_first()?;
        Some(Self { first, rest })
    }

    fn slots<const INTRINSIC: bool>(&self, holder: Value, initializer: Value, completes_keys: bool) -> [Value; GroupSlot::COUNT] {
        let mut slots = [Value::UNDEFINED; GroupSlot::COUNT];
        slots[..MemberSlot::COUNT].copy_from_slice(&self.first.slots(Value::UNDEFINED));
        slots[GroupSlot::Holder as usize] = holder;
        slots[GroupSlot::Initializer as usize] = initializer;
        slots[GroupSlot::State as usize] = phase_value(Phase::Cold);
        slots[GroupSlot::CompletesKeys as usize] = Value::boolean(completes_keys);
        slots[GroupSlot::MaterializesOnWrite as usize] =
            Value::boolean(INTRINSIC || self.first.redefined || self.rest.iter().any(|member| member.redefined));
        slots[GroupSlot::Members as usize] = Value::number((1 + self.rest.len()) as f64);
        slots
    }

    /// The keys of the members after the first, in definition order, which follow the
    /// group's slots; the first member's key is its own `MemberSlot::Key`.
    fn rest_keys(&self) -> impl ExactSizeIterator<Item = Value> + '_ {
        self.rest.iter().map(|member| member.key.slot())
    }
}

/// A group is one lazy block (`quench_stack::lazy::Block`): its source is the group's
/// environment, its initializer runs on the first demand, and its phase lives in the group's
/// `State` slot, which the collector traces and a snapshot keeps (`Holds`).
pub(in crate::vm) struct GuestGroup;

impl Block for GuestGroup {
    type Source = Value;
    type Ready = ();
    type Ctx<'c> = (&'c mut Vm, &'c ResidualProgram);
    type Error = JsError;

    fn materialize(group: &Value, (vm, p): Self::Ctx<'_>) -> Result<(), JsError> {
        vm.build_lazy_group(p, *group)
    }
}

/// The guest heap as the store of its groups' phases.
struct GroupStore<'a> {
    vm: &'a mut Vm,
    program: &'a ResidualProgram,
}

impl Holds<GuestGroup> for GroupStore<'_> {
    fn phase(&self, group: &Value) -> Phase {
        self.vm.lazy_group_state(*group)
    }

    fn set_phase(&mut self, group: &Value, phase: Phase) {
        self.vm.set_lazy_group_state(*group, phase);
    }

    fn ctx(&mut self) -> (&mut Vm, &ResidualProgram) {
        (&mut *self.vm, self.program)
    }
}

/// A phase as its group's `State` slot keeps it: its `repr(u8)` discriminant.
fn phase_value(phase: Phase) -> Value {
    Value::number(f64::from(phase as u8))
}

fn phase_of(value: Value) -> Phase {
    match value.as_number() {
        Some(state) if state == f64::from(Phase::Cold as u8) => Phase::Cold,
        Some(state) if state == f64::from(Phase::Materializing as u8) => Phase::Materializing,
        _ => Phase::Ready,
    }
}

impl Vm {
    /// Intern in definition order before any definition can reenter. Atom ids
    /// live for the realm, so later names need neither heap strings nor roots.
    pub(super) fn define_lazy_names<'a>(
        &mut self,
        program: &ResidualProgram,
        holder: Value,
        names: impl Iterator<Item = (&'a str, bool)>,
        completes_keys: bool,
        initializer: Value,
    ) -> Result<(), JsError> {
        let members: smallvec::SmallVec<[LazyMember; 1]> = names
            .map(|(name, enumerable)| LazyMember::named(self.intern_atom(name), enumerable))
            .collect();
        self.with_call_roots([holder, initializer], |vm| {
            vm.define_lazy_data_properties(program, holder, &members, completes_keys, initializer)
        })
    }

    /// Single-member groups need no member list. Resolve the name once,
    /// preserving definition order across holders and independent writes.
    pub(crate) fn define_lazy_slots<'a>(
        &mut self,
        holders: &[RootId],
        names: impl Iterator<Item = &'a str>,
        enumerable: bool,
        initializer: RootId,
    ) -> Result<(), JsError> {
        let initializer = self.embedding_value(initializer)?;
        let program = self.embedding_program()?;
        for name in names {
            let member = LazyMember::named(self.intern_atom(name), enumerable);
            for &holder in holders {
                let holder = self.embedding_value(holder)?;
                self.with_call_roots([holder, initializer], |vm| {
                    vm.define_lazy_data_properties(&program, holder, &[member], false, initializer)
                })?;
            }
        }
        Ok(())
    }

    /// Defines each of `members` on `holder` as one lazy group of configurable properties
    /// that `initializer` defines when any of them is observed. With `completes_keys`, the
    /// initializer also adds keys the members do not name, and listing the holder's keys
    /// materializes the group first (`complete_lazy_keys`).
    pub(crate) fn define_lazy_data_properties(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        members: &[LazyMember],
        completes_keys: bool,
        initializer: Value,
    ) -> Result<(), JsError> {
        let Some(row) = LazyGroupRow::of(members) else { return Ok(()) };
        let slots = row.slots::<false>(holder, initializer, completes_keys);
        self.publish_lazy_group(p, holder, row, &slots)
    }

    /// A native may still need its intrinsic after script replaces or deletes
    /// the global. Bind that policy before the accessor becomes observable.
    pub(super) fn define_lazy_builtin_namespace(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        name: &str,
        initializer: Value,
    ) -> Result<(), JsError> {
        let first = LazyMember::named(self.intern_atom(name), false);
        let row = LazyGroupRow { first, rest: &[] };
        let slots = row.slots::<true>(holder, initializer, false);
        self.with_call_roots([holder, initializer], |vm| {
            vm.publish_lazy_group(p, holder, row, &slots)
        })
    }

    fn publish_lazy_group(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        row: LazyGroupRow<'_>,
        slots: &[Value; GroupSlot::COUNT],
    ) -> Result<(), JsError> {
        let group = self.native_environment_joined(slots, row.rest_keys());
        // Tie the first member to its own group before publishing any accessor.
        *self.heap.environment_slot_mut(group, MemberSlot::Group as usize)
            .expect("fresh lazy environment has a member prefix") = group;
        self.with_call_roots([group], |vm| {
            // Every member's accessor first, each rooted as it is made; then the members land
            // in definition order as runs of adds that publish the holder's shape once.
            let start = vm.active.call_roots.len();
            for (index, &member) in std::iter::once(&row.first).chain(row.rest).enumerate() {
                let environment = if index == 0 {
                    group
                } else {
                    vm.native_environment(&member.slots(group))
                };
                let accessor = vm.native_in(Native::LazyDataProperty, environment, Some(vm.realm.globals));
                vm.active.call_roots.push(accessor);
            }
            let outcome = vm.add_lazy_members(p, holder, row, start);
            vm.active.call_roots.truncate(start);
            outcome
        })
    }

    /// Defines `row`'s members on `holder` with the accessors rooted from call root `start`.
    fn add_lazy_members(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        row: LazyGroupRow<'_>,
        start: usize,
    ) -> Result<(), JsError> {
        let members: smallvec::SmallVec<[LazyMember; 16]> =
            std::iter::once(row.first).chain(row.rest.iter().copied()).collect();
        let mut keys: smallvec::SmallVec<[PropertyKey; 16]> = smallvec::SmallVec::new();
        for member in &members {
            keys.push(match member.key {
                DefinitionKey::Name(atom) => PropertyKey::string(atom),
                DefinitionKey::Guest(value) => self.definition_key(value)?,
            });
        }
        let mut done = 0;
        while done < members.len() {
            let accessors = &self.active.call_roots[start + done..start + members.len()];
            let rows: smallvec::SmallVec<[(PropertyKey, Value, PropertyAttributes); 16]> = accessors
                .iter()
                .zip(&members[done..])
                .zip(&keys[done..])
                .map(|((&accessor, member), &key)| {
                    (key, Value::UNDEFINED, lazy_member_record(member, accessor).fold_attributes(DEFAULT_PROPERTY_ATTRIBUTES, true))
                })
                .collect();
            let taken = self.add_vacant_run(holder, rows.len(), |index| rows[index]);
            if taken == 0 {
                let accessor = self.active.call_roots[start + done];
                self.define_lazy_member(p, holder, members[done], accessor)?;
            }
            done += taken.max(1);
        }
        Ok(())
    }

    /// Publish a prepared member. Definition order is observable through proxies.
    fn define_lazy_member(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        member: LazyMember,
        accessor: Value,
    ) -> Result<(), JsError> {
        if !self.define_key_record(p, holder, member.key, lazy_member_record(&member, accessor))? {
            return Err(self.expected_error(p, Expected::CannotDefineLazyDataProperty));
        }
        Ok(())
    }

    fn lazy_data_properties(
        &self,
        holder: Value,
    ) -> impl Iterator<Item = (PropertyKey, Value)> + '_ {
        // A holder with no accessor pair in its shape and no indexed descriptor holds no lazy
        // member (`lazy_data_accessor`): its keys are not walked.
        let object = self.object_data(holder).filter(|object| {
            object.has_indexed_descriptors(&self.heap.extras_arena)
                || self.shape_may_have_accessor_pairs(object.shape())
        });
        let named = object
            .into_iter()
            .flat_map(|object| self.shape_entries(object.shape()))
            .map(|(key, _)| key);
        let indexed = object
            .filter(|object| object.has_indexed_descriptors(&self.heap.extras_arena))
            .into_iter()
            .flat_map(move |_| {
                self.descriptors
                    .keys()
                    .filter_map(move |(owner, key)| (*owner == holder).then_some(*key))
            });
        named
            .chain(indexed)
            .filter_map(move |key| self.lazy_data_group(holder, key).map(|group| (key, group)))
    }

    /// The getter (no argument) and setter (one argument) of a lazy data property.
    pub(super) fn lazy_data_property_access(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let member = self
            .active_native_env()
            .ok_or_else(|| JsError("lazy data property requires its environment".into()))?;
        let group = self.member_slot(member, MemberSlot::Group);
        let key = self.lazy_member_key(member)?;
        let holder = self.group_slot(group, GroupSlot::Holder);
        let still_lazy = |vm: &Self| vm.lazy_data_group(holder, key) == Some(group);
        let watched = self.watched_lazy_member(holder, key);
        match args.first() {
            Some(&value) if receiver == holder && still_lazy(self) && !watched => {
                self.replace_lazy_data_property(holder, key, value)?;
                Ok(Value::UNDEFINED)
            }
            Some(&value) => {
                self.materialize_lazy_group(p, group)?;
                self.set_materialized_lazy_member(p, holder, key, value, receiver)?;
                Ok(Value::UNDEFINED)
            }
            None => {
                self.materialize_lazy_group(p, group)?;
                // Still lazy only while its group's initialization is under way: the member
                // reads as `undefined` instead of re-entering it.
                if still_lazy(self) {
                    return Ok(Value::UNDEFINED);
                }
                self.get_lazy_key(p, holder, key, receiver)
            }
        }
    }

    /// Assigns `value` to the materialized member `key` of `holder`, as a set with `receiver`.
    fn set_materialized_lazy_member(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        key: PropertyKey,
        value: Value,
        receiver: Value,
    ) -> Result<(), JsError> {
        match key {
            PropertyKey::String(atom) => {
                self.set_property_with_receiver(p, holder, atom, value, receiver)?;
            }
            PropertyKey::Symbol(symbol) => {
                self.set_symbol_property_with_receiver(p, holder, symbol, value, receiver)?;
            }
            PropertyKey::Private(..) => {
                return Err(JsError("lazy data property key is not private".into()));
            }
        }
        Ok(())
    }
}
