//! The realm's intrinsics as the host bootstrap left them. A host builds its builtin modules
//! with these originals in place, the way Node's builtins use primordials captured before
//! user code runs, so a script's mutation of an intrinsic never reaches builtin loading and a
//! builtin can be built on first use instead of at startup.
//!
//! Properties are read from their shape slots; single-property queries use the canonical layout
//! lookup. A key becomes a JavaScript value only when a property has to be redefined. A holder is
//! recorded as its shape and slot values: the shape already names each property's key, slot and
//! attributes, so the snapshot costs one value per property, and a holder still in that shape
//! with those values compares without lookups.


use crate::heap::mutation::Integrity;
use super::*;
use crate::vm::static_atoms::PropertyName;
use crate::api::DescriptorFields;
use quench_edge::ShapeId;

mod snapshot;

/// A slot's snapshot value: a deleted slot reads as `undefined`.
fn snapshot_value(slot: Value) -> Value {
    if slot.is_deleted() { Value::UNDEFINED } else { slot }
}

/// A shape-held property's state: the slot value (unused by an accessor) and its attributes.
#[derive(Clone, Copy, PartialEq)]
struct SlotProperty {
    value: Value,
    attributes: PropertyAttributes,
}

impl SlotProperty {
    fn values(&self) -> impl Iterator<Item = Value> {
        [
            Some(self.value),
            self.attributes.getter,
            self.attributes.setter,
        ]
        .into_iter()
        .flatten()
    }
}

/// An intrinsic holder as the snapshot was sealed: its shape, which gives every own property's
/// key, slot and attributes, and its slot values. Shape compaction keeps the shape alive.
struct SealedHolder {
    holder: Value,
    shape: ShapeId,
    values: Box<[Value]>,
}

/// A property holding its original during the outermost `enter_startup_intrinsics`, with the
/// state the script had given it (`None` when it had deleted the property).
#[derive(Clone, Copy)]
struct SwappedProperty {
    holder: Value,
    key: PropertyKey,
    previous: Option<SlotProperty>,
}

#[derive(Default)]
pub(super) struct StartupIntrinsics {
    /// The sealed holders; they and their values are roots read from here.
    holders: Vec<SealedHolder>,
    /// Open `enter_startup_intrinsics` calls; only the outermost one swaps.
    depth: usize,
    swapped: Vec<SwappedProperty>,
    regexp: Option<super::regexp::LegacyRegExpSnapshot>,
    /// Valid until any constant-marked holder clears its `CONSTANT_FORM` mark on write.
    intact: Option<Rc<crate::code_dependencies::Validity>>,
    /// Whether every root above was old (marked) when the last collection ended. A minor
    /// collection then leaves them out: an old value's mark stays until the next full
    /// collection, which traces every root, and a write into an old holder logs it for the
    /// minor collection anyway, so pushing them would only pop thousands of marked values.
    /// Any change to the roots clears it.
    pub(super) roots_old: bool,
}

impl StartupIntrinsics {
    /// The sealed shapes, which compaction must keep.
    pub(super) fn sealed_shapes(&self) -> impl Iterator<Item = ShapeId> + '_ {
        self.holders.iter().map(|holder| holder.shape)
    }

    /// Follows shape compaction (`mapping` from old to new shape ids).
    pub(super) fn remap_shapes(&mut self, mapping: &[Option<ShapeId>]) {
        for holder in &mut self.holders {
            holder.shape = mapping[holder.shape.index()].expect("a startup holder's shape survives compaction");
        }
    }
}

impl Vm {
    /// Read a captured data property without temporarily changing guest state.
    /// This also works after a script makes its replacement non-configurable.
    pub(crate) fn startup_data_property(&self, holder: Value, name: PropertyName<'_>) -> Option<Value> {
        let key = PropertyKey::string(self.lookup_property_name(name)?);
        let sealed = self
            .startup_intrinsics
            .holders
            .iter()
            .find(|sealed| sealed.holder == holder)?;
        let slot = self.property_shape_slot(sealed.shape, key)?;
        let attributes = self.shape_slot_attributes(sealed.shape, slot)?;
        (!attributes.accessor).then(|| sealed.values.get(slot.index()).copied().unwrap_or(Value::UNDEFINED))
    }

    pub(crate) fn has_startup_global_name(&self, name: &str) -> bool {
        let Some(atom) = self.lookup_atom(name) else {
            return false;
        };
        self.startup_intrinsics
            .holders
            .iter()
            .find(|holder| holder.holder == self.realm.globals)
            .is_some_and(|holder| self.shape_slot(holder.shape, atom).is_some())
    }

    /// Whether a minor collection may leave out `startup_intrinsic_roots` (`roots_old`). A holder
    /// that has left its sealed shape roots that shape's symbols and accessors, which are new
    /// roots, so this is false while any holder has.
    pub(super) fn startup_roots_old(&self) -> bool {
        self.startup_intrinsics.roots_old
            && !self
                .startup_intrinsics
                .holders
                .iter()
                .any(|sealed| self.holder_left_sealed_shape(sealed))
    }

    /// Values the snapshot keeps alive: holders, their sealed values, the symbol keys and
    /// accessor functions of the sealed shapes a holder has left, and the script's state of a swap.
    pub(super) fn startup_intrinsic_roots(&self) -> impl Iterator<Item = Value> + '_ {
        let intrinsics = &self.startup_intrinsics;
        intrinsics
            .holders
            .iter()
            .flat_map(|sealed| {
                std::iter::once(sealed.holder)
                    .chain(sealed.values.iter().copied())
                    .chain(self.left_shape_roots(sealed))
            })
            .chain(
                intrinsics
                    .swapped
                    .iter()
                    .flat_map(|swapped| swapped.previous.iter().flat_map(SlotProperty::values)),
            )
    }

    /// The symbol keys and accessor functions of `sealed`'s shape, derived only for a holder that
    /// has left it. A holder still in its sealed shape reaches them through its own shape.
    fn left_shape_roots(&self, sealed: &SealedHolder) -> Vec<Value> {
        let mut roots = Vec::new();
        if self.holder_left_sealed_shape(sealed) {
            super::gc::append_shape_roots(&self.shapes, &self.shape.accessors, sealed.shape, &mut roots);
        }
        roots
    }

    /// Whether `sealed`'s holder is no longer in its sealed shape (or is gone).
    fn holder_left_sealed_shape(&self, sealed: &SealedHolder) -> bool {
        self.object_data(sealed.holder)
            .is_none_or(|object| object.shape() != sealed.shape)
    }

    /// Records the intrinsics: every own shape property of the global object, of each object a
    /// global property holds, and of that object's `prototype`.
    #[quench_macros::test_visible]
    pub(crate) fn seal_startup_intrinsics(&mut self) {
        let globals = self.realm.globals;
        let prototype_atom = crate::vm::static_atoms::static_atom!("prototype");
        self.startup_intrinsics.holders = self.capture_intrinsics(globals, prototype_atom);
        self.startup_intrinsics.roots_old = false;
        self.mark_holders_intact();
    }

    fn mark_holders_intact(&mut self) {
        for index in 0..self.startup_intrinsics.holders.len() {
            if !self.holder_marked_intact(index) {
                let holder = self.startup_intrinsics.holders[index].holder;
                self.heap.mark_own_constant(holder);
            }
        }
        self.startup_intrinsics.intact =
            Some(crate::code_dependencies::Validity::until_constant_write());
    }

    fn all_holders_intact(&self) -> bool {
        self.startup_intrinsics
            .intact
            .as_ref()
            .is_some_and(|intact| intact.is_valid())
    }

    fn holder_marked_intact(&self, index: usize) -> bool {
        let holder = self.startup_intrinsics.holders[index].holder;
        self.object_data(holder)
            .is_some_and(Object::holds_constant_mark)
    }

    fn capture_intrinsics(&self, globals: Value, prototype_atom: Atom) -> Vec<SealedHolder> {
        let Some(global) = self.sealed_holder(globals) else {
            return Vec::new();
        };
        let slots = super::shape_lookup::active_shape_attributes(&self.shapes, global.shape);
        let mut holders = vec![global];
        let mut seen = FxHashSet::from_iter([globals]);
        // Slot order includes deletion holes. Read the captured column directly, skipping
        // accessors before interpreting a raw slot as a guest value.
        for (slot, entry) in slots.into_iter().enumerate() {
            let Some((_, attributes)) = entry else { continue };
            let value = holders[0].values[slot];
            if attributes.accessor || !self.is_object_like(value) {
                continue;
            }
            let prototype = self
                .own_property(value, prototype_atom)
                .filter(|prototype| self.is_object_like(*prototype));
            for holder in std::iter::once(value).chain(prototype) {
                if seen.insert(holder) {
                    holders.extend(self.sealed_holder(holder));
                }
            }
        }
        holders
    }

    /// A namespace built after bootstrap joins the captured intrinsics before guest code
    /// can change it. Its one-time initialization owns this transition.
    pub(super) fn seal_initialized_intrinsic(&mut self, holder: Value) {
        if self.startup_intrinsics.holders.is_empty() {
            return;
        }
        let sealed = self
            .sealed_holder(holder)
            .expect("initialized intrinsic has shape slots");
        self.startup_intrinsics.holders.push(sealed);
        self.startup_intrinsics.roots_old = false;
        self.heap.mark_own_constant(holder);
    }

    /// The same projection seals and compares a holder. Missing or deleted
    /// slots have the snapshot value `undefined`, including dictionary holes.
    /// A flat run is read as one slice; other storage reads slot by slot.
    fn intrinsic_values(&self, object: &Object, count: usize) -> Vec<Value> {
        if let Some(slots) = self.heap.flat_property_slice(object, count) {
            return slots.iter().copied().map(snapshot_value).collect();
        }
        (0..count)
            .map(self.heap.property_reader(object))
            .map(|slot| slot.unwrap_or(Value::UNDEFINED))
            .collect()
    }

    /// Whether `object`'s first `expected.len()` slots project to `expected`.
    fn intrinsic_values_equal(&self, object: &Object, expected: &[Value]) -> bool {
        if let Some(slots) = self.heap.flat_property_slice(object, expected.len()) {
            return slots
                .iter()
                .zip(expected)
                .all(|(&slot, &value)| snapshot_value(slot) == value);
        }
        (0..expected.len())
            .map(self.heap.property_reader(object))
            .map(|slot| slot.unwrap_or(Value::UNDEFINED))
            .eq(expected.iter().copied())
    }

    /// `holder`'s current shape and slot values.
    fn sealed_holder(&self, holder: Value) -> Option<SealedHolder> {
        let object = self.object_data(holder)?;
        let shape = object.shape();
        let count = self.shapes[shape.index()].storage_len();
        Some(SealedHolder {
            holder,
            shape,
            values: self.intrinsic_values(object, count).into_boxed_slice(),
        })
    }

    /// Whether sealed holder `index` is still in its sealed shape with its sealed values.
    fn holder_unchanged(&self, index: usize) -> bool {
        let sealed = &self.startup_intrinsics.holders[index];
        self.object_data(sealed.holder).is_some_and(|object| {
            object.shape() == sealed.shape && self.intrinsic_values_equal(object, &sealed.values)
        })
    }

    /// Sealed holder `index`'s recorded properties: key and original state.
    fn sealed_properties(&self, index: usize) -> Vec<(PropertyKey, SlotProperty)> {
        let sealed = &self.startup_intrinsics.holders[index];
        super::shape_lookup::active_shape_attributes(&self.shapes, sealed.shape)
            .into_iter()
            .enumerate()
            .filter_map(|(slot, entry)| {
                let (key, attributes) = entry?;
                let raw = sealed.values.get(slot).copied();
                let value = if attributes.slot_accessors() {
                    None
                } else {
                    raw
                };
                let attributes =
                    attributes.attributes(&self.shape.accessors, || self.slot_held_accessors(attributes, raw));
                let value = value.unwrap_or(Value::UNDEFINED);
                Some((key, SlotProperty { value, attributes }))
            })
            .collect()
    }

    /// Puts every recorded intrinsic back to its sealed state until the matching
    /// `leave_startup_intrinsics`. A property the script made non-configurable keeps its state.
    #[quench_macros::test_visible]
    pub(crate) fn enter_startup_intrinsics(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        self.startup_intrinsics.roots_old = false;
        self.startup_intrinsics.depth += 1;
        if self.startup_intrinsics.depth > 1 {
            return Ok(());
        }
        self.startup_intrinsics.regexp = Some(self.snapshot_regexp_legacy());
        if self.all_holders_intact() {
            return Ok(());
        }
        for index in 0..self.startup_intrinsics.holders.len() {
            if self.holder_marked_intact(index) || self.holder_unchanged(index) {
                continue;
            }
            self.swap_changed_holder(p, index)?;
        }
        Ok(())
    }

    fn swap_changed_holder(&mut self, p: &ResidualProgram, index: usize) -> Result<(), JsError> {
        let holder = self.startup_intrinsics.holders[index].holder;
        for (key, original) in self.sealed_properties(index) {
            let current = self.slot_property(holder, key);
            if current == Some(original) {
                continue;
            }
            // Recorded first: once overwritten, the script's values are rooted only here.
            self.startup_intrinsics.swapped.push(SwappedProperty {
                holder,
                key,
                previous: current,
            });
            // A collection inside this loop may have found the roots old: this one is new.
            self.startup_intrinsics.roots_old = false;
            if !self.redefine_slot_property(p, holder, key, original)? {
                self.startup_intrinsics.swapped.pop();
            }
        }
        Ok(())
    }

    /// Returns the script's own state after the outermost `enter_startup_intrinsics`. A holder
    /// the host changed meanwhile (a lazy data property it materialized) keeps the change: its
    /// state, with the originals still in place, becomes its sealed state.
    #[quench_macros::test_visible]
    pub(crate) fn leave_startup_intrinsics(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        self.startup_intrinsics.roots_old = false;
        self.startup_intrinsics.depth -= 1;
        if self.startup_intrinsics.depth > 0 {
            return Ok(());
        }
        if self.startup_intrinsics.swapped.is_empty() && self.all_holders_intact() {
            if let Some(snapshot) = self.startup_intrinsics.regexp.take() {
                self.restore_regexp_legacy(snapshot);
            }
            return Ok(());
        }
        self.seal_changed_holders();
        let had_swaps = !self.startup_intrinsics.swapped.is_empty();
        // The swap list stays traced until every script value is back in place.
        let outcome = self.restore_swapped(p);
        self.startup_intrinsics.swapped.clear();
        if let Some(snapshot) = self.startup_intrinsics.regexp.take() {
            self.restore_regexp_legacy(snapshot);
        }
        if had_swaps {
            self.startup_intrinsics.intact = None;
        } else if outcome.is_ok() {
            self.mark_holders_intact();
        }
        outcome
    }

    /// Replaces each holder the host changed meanwhile with its sealed state.
    fn seal_changed_holders(&mut self) {
        for index in 0..self.startup_intrinsics.holders.len() {
            if self.holder_marked_intact(index) || self.holder_unchanged(index) {
                continue;
            }
            let holder = self.startup_intrinsics.holders[index].holder;
            let Some(sealed) = self.sealed_holder(holder) else {
                continue;
            };
            self.startup_intrinsics.holders[index] = sealed;
            self.startup_intrinsics.roots_old = false;
        }
    }

    /// Puts back the script's own value of every swapped slot, last swap first.
    fn restore_swapped(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let swapped = self.startup_intrinsics.swapped.clone();
        let mut outcome = Ok(());
        for swap in swapped.iter().rev() {
            let result = match swap.previous {
                Some(previous) => self
                    .redefine_slot_property(p, swap.holder, swap.key, previous)
                    .map(|_| ()),
                None => {
                    let key = self.property_key_value(swap.key);
                    self.object_delete_property(p, &[swap.holder, key])
                        .map(|_| ())
                }
            };
            outcome = outcome.and(result);
        }
        outcome
    }

    /// `holder`'s own shape-held property `key`, read without allocating.
    fn slot_property(&self, holder: Value, key: PropertyKey) -> Option<SlotProperty> {
        let (_, slot) = self.object_property_slot(holder, key)?;
        let object = self.object_data(holder)?;
        let attributes = self.slot_attributes(object, slot)?;
        let value = self
            .slot_data_value(object, slot)
            .unwrap_or(Value::UNDEFINED);
        Some(SlotProperty { value, attributes })
    }

    /// Restore a trusted snapshot, including a guest's non-configurable replacement.
    /// This internal scope must capture the startup value even after a guest freezes
    /// its replacement. Ordinary guest definitions still use normal descriptor rules;
    /// both entering and leaving this scope restore complete descriptor state.
    fn redefine_slot_property(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        key: PropertyKey,
        property: SlotProperty,
    ) -> Result<bool, JsError> {
        if let Some(mut attributes) = self.property_attributes(holder, key)
            && !attributes.configurable
        {
            attributes.configurable = true;
            self.set_property_attributes(holder, key, attributes);
        }
        let extensible = self.object_data(holder).is_some_and(|object| object.is_extensible(self.heap.extras_arena()));
        if !extensible {
            self.heap.object_mutation(holder)
                .expect("sealed intrinsic holder")
                .set_integrity(Integrity::Extensible(true));
        }
        let key = self.property_key_value(key);
        let record =
            DescriptorFields::<Value>::from_attributes(property.value, property.attributes);
        let result = self.with_call_roots([key], |vm| {
            vm.define_own_property_record(p, holder, key, record)
        });
        if !extensible {
            self.heap.object_mutation(holder)
                .expect("sealed intrinsic holder")
                .set_integrity(Integrity::Extensible(false));
        }
        result
    }

    /// `key` as a JavaScript property key value.
    pub(in crate::vm) fn property_key_value(&mut self, key: PropertyKey) -> Value {
        match key {
            PropertyKey::String(atom) | PropertyKey::Private(_, atom) => {
                self.heap.alloc_string(self.atom_value(atom))
            }
            PropertyKey::Symbol(symbol) => symbol,
        }
    }
}

