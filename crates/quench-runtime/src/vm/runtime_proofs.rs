//! The VM's proved facts about intrinsics and prototype chains (`RuntimeProofs`).

use quench_rows::SlotIndex;
use crate::vm::cache_dependents::HeldCache;
use super::*;
use quench_edge::ShapeId;

/// Proved facts about intrinsics and prototype chains, each retired when what it read changes.
#[quench_macros::test_visible]
pub struct RuntimeProofs {
    /// Functions proved to be the current realm's natives (`Vm::is_current_realm_native`).
    pub(super) realm_native: iterators::RealmNativeProofs,
    /// The step natives an iteration proved (`Vm::proved_step_native`), one per `StepNative`.
    pub(super) step_native: [iterators::StepNativeProof; iterators::STEP_NATIVES],
    pub(super) symbol_write: std::rc::Rc<symbol_write_proof::SymbolWriteProofs>,
    pub(super) symbol_load: symbol_load_proof::SymbolLoadProofs,
    /// The last proof of ArraySpeciesCreate's plain-array answer (`Vm::array_species_is_array_create`).
    pub(super) array_species: std::rc::Rc<std::cell::RefCell<Option<array::ArraySpeciesProof>>>,
    /// An array shape no `@@isConcatSpreadable` reaches, while the cell of `Array.prototype`
    /// and `Object.prototype` holds (`Vm::concat_spreadable_absent`).
    pub(super) concat_spreadable: std::rc::Rc<std::cell::RefCell<Option<HeldCache<ShapeId>>>>,
    pub(super) species_slot: std::cell::RefCell<Option<object_get::SpeciesSlotProof>>,
    /// That an iterator prototype's chain lacks a name (`Vm::iterator_lacks_property`): the
    /// prototype and the name (`PropertyKey::key32`), held on the chain it was proved over.
    pub(super) iterator_absence: std::cell::RefCell<Option<HeldCache<(Value, Atom)>>>,
    /// That a realm's `%Object.prototype%` chain lacks `then` (`Vm::then_absence_proved`): the
    /// prototype, held on the chain it was proved over.
    pub(super) then_absence: Option<HeldCache<Value>>,
    /// The last proof that a promise's species constructor is `%Promise%` (`promise_species_proved`).
    pub(super) promise_species:
        std::rc::Rc<std::cell::RefCell<Option<HeldCache<promise::PromiseSpeciesProof>>>>,
    /// Non-dictionary constructor shapes verified to have no own `@@hasInstance` and a
    /// data `prototype` at the paired slot, direct-mapped by shape; derived from shapes, so
    /// field-cache invalidation clears them.
    pub(super) instanceof_constructor_layouts:
        [Option<(ShapeId, SlotIndex)>; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// What `key in object` answered of receiver shapes and keys (`in_presence`), direct-mapped; derived from
    /// shapes, so field-cache invalidation clears it.
    pub(super) in_presences: std::rc::Rc<std::cell::RefCell<in_presence::InPresenceTable>>,
    /// Constructor prototypes (a subclass's parent constructor, `%TypedArray%`) proved to
    /// inherit the native `@@hasInstance` (`Vm::inherits_native_has_instance`): each with the
    /// depth of the chain its proof read, held on that chain (`Vm::hold_chain`). The proof marks
    /// every link of the chain a prototype, so a change to one, or its death, empties it.
    /// Direct-mapped by the holder.
    pub(super) instanceof_inheriting_holders:
        [Option<(Value, u8, HeldCache<()>)>; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// Holders proved to hold the native `Function.prototype[@@hasInstance]` as their own writable or
    /// configurable data property (`Vm::remember_own_holder`), each held on its values, so a write to
    /// any of them empties the proof. Direct-mapped by the holder.
    pub(super) instanceof_own_holders:
        [Option<(Value, HeldCache<()>)>; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// Per constructor, direct-mapped by its value, the link of its `prototype` object, held on
    /// the constructor's values and on the chain it inherits `@@hasInstance` through
    /// (`Vm::proved_instanceof`).
    pub(super) instanceof: [Option<(Value, HeldCache<crate::heap::ProtoLink>)>; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// An object verified to hold the native `Function.prototype[@@hasInstance]` as a
    /// non-writable, non-configurable data property, which it then holds for its lifetime;
    /// rooted so the identity stays meaningful. `Value::NULL` when none.
    pub(super) instanceof_has_instance_holder: Value,
    /// `instanceof_has_instance_holder` as a prototype link (`ProtoLink::of`), set with it,
    /// so the steady `instanceof` compares a constructor's link undecoded.
    pub(super) instanceof_has_instance_link: ProtoLink,
}

impl RuntimeProofs {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            realm_native: super::iterators::RealmNativeProofs::new(),
            step_native: Default::default(),
            symbol_write: Default::default(),
            symbol_load: Default::default(),
            array_species: Default::default(),
            concat_spreadable: Default::default(),
            species_slot: Default::default(),
            iterator_absence: Default::default(),
            then_absence: None,
            promise_species: Default::default(),
            instanceof_constructor_layouts: [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
            in_presences: std::rc::Rc::new(std::cell::RefCell::new(std::array::from_fn(|_| None))),
            instanceof_inheriting_holders: std::array::from_fn(|_| None),
            instanceof_own_holders: std::array::from_fn(|_| None),
            instanceof:std::array::from_fn(|_| None),
            instanceof_has_instance_holder: Value::NULL,
            instanceof_has_instance_link: crate::heap::ProtoLink::NULL,
        }
    }
}
