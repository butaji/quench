use super::object_descriptors::PropertyDescriptorRecord;
use super::promise::PromiseState;
use super::property_key::PropertyKey;
use super::*;
use crate::code_dependencies::IntactFuse;
use crate::heap::{HelperPhase, IteratorZipMode};

/// Registered iterators of one Map or Set before registration first prunes the finished and
/// collected ones (`Vm::collection_iterator`); below it the registry stays as appended.
const ITERATOR_REGISTRY_PRUNE_START: usize = 8;

#[derive(Clone, Copy)]
enum IteratorPrimitiveHandling {
    IterateStrings,
    Reject,
}

enum IteratorHelperFailure {
    Step(JsError),
    Abrupt(JsError),
}

impl From<JsError> for IteratorHelperFailure {
    fn from(error: JsError) -> Self {
        Self::Abrupt(error)
    }
}

/// The slots of an iterator result's shape (`Vm::iterator_result`): `value`, then `done`.
pub(super) const ITERATOR_RESULT_VALUE_SLOT: usize = 0;
pub(super) const ITERATOR_RESULT_DONE_SLOT: usize = 1;

#[path = "collection_steps.rs"]
mod collection_steps;
#[path = "iterator_in_place.rs"]
mod iterator_in_place;
#[allow(unused_imports)]
pub use iterator_in_place::InPlaceStep;

mod array_steps;
mod async_sync_bridge;
mod generator_install;
mod helper_lifecycle;
mod helper_operators;
mod iterator_constructors;
mod iterator_protocol;
mod iterator_prototype_install;
mod iterator_terminal;
mod next_methods;
mod spread_collection;
mod zip_combinator;
mod zip_inputs;

/// The stores `Vm::intact_iteration_kind` proves iterate by their own contents.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IterationSource {
    Array,
    Set,
    Map,
    String,
}

/// What an iteration step's call is (`Vm::iteration_step`): one the lane makes in place, of
/// an array iterator or a generator, or any other call.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IterationStep {
    Array,
    Generator,
    /// A String, Map or Set iterator's (`collection_steps`).
    Collection,
    Call,
}

/// The slots of `RealmNativeProofs`, a power of two: a native's slot is its discriminant's low bits.
const REALM_NATIVE_PROOFS: usize = 16;

/// Functions proved to be the current realm's own (or a shared) native of a kind
/// (`Vm::is_current_realm_native`), one per slot keyed by the native. A function record's kind
/// and realm never change, and `is_shared_native` reads a table that only grows, so a proof
/// holds until the realm changes (`Vm::swap_realm_global`) or a collection may free the
/// function and give its id to another record (`Vm::collect_inner`); both forget every proof.
/// The proofs are not roots: a proved function that dies is forgotten by the collection that
/// frees it, before any id is reused.
pub(super) struct RealmNativeProofs([std::cell::Cell<(u64, u16)>; REALM_NATIVE_PROOFS]);

impl RealmNativeProofs {
    /// A slot's key that no native has (`Native::COUNT` is far below it).
    const NONE: u16 = u16::MAX;

    pub(super) const fn new() -> Self {
        Self([const { std::cell::Cell::new((0, Self::NONE)) }; REALM_NATIVE_PROOFS])
    }

    #[inline(always)]
    fn slot(native: Native) -> usize {
        native as usize & (REALM_NATIVE_PROOFS - 1)
    }

    #[inline(always)]
    fn holds(&self, value: Value, native: Native) -> bool {
        self.0[Self::slot(native)].get() == (value.to_bits(), native as u16)
    }

    fn note(&self, value: Value, native: Native) {
        self.0[Self::slot(native)].set((value.to_bits(), native as u16));
    }

    pub(super) fn forget(&self) {
        for slot in &self.0 {
            slot.set((0, Self::NONE));
        }
    }
}

/// The step natives whose identity an iteration proves once (`Vm::proved_step_native`).
#[derive(Clone, Copy)]
pub(super) enum StepNative {
    ArrayIteratorNext,
    GeneratorNext,
}

/// How many `StepNative`s there are.
pub(super) const STEP_NATIVES: usize = 2;

/// One proved step native: the method's bits, the collection epoch and realm it was proved in.
/// The default proves nothing: no value has the bits `u64::MAX`.
pub(super) struct StepNativeProof {
    method: std::cell::Cell<u64>,
    epoch: std::cell::Cell<u64>,
    realm: std::cell::Cell<Value>,
}

impl Default for StepNativeProof {
    fn default() -> Self {
        Self {
            method: std::cell::Cell::new(u64::MAX),
            epoch: std::cell::Cell::new(0),
            realm: std::cell::Cell::new(Value::UNDEFINED),
        }
    }
}

impl Vm {
    /// The attributes of a builtin method: writable and configurable, not enumerable.
    pub(super) fn set_builtin_method_attributes(&mut self, object: Value, key: PropertyKey) {
        self.set_property_attributes(
            object,
            key,
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
    }

    /// The attributes of a builtin constant: read-only and configurable, not enumerable.
    pub(super) fn set_builtin_constant_attributes(&mut self, object: Value, key: PropertyKey) {
        self.set_property_attributes(
            object,
            key,
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
    }

    /// The attributes of a builtin fixed property: read-only and non-configurable, not enumerable.
    pub(super) fn set_builtin_fixed_attributes(&mut self, object: Value, key: PropertyKey) {
        self.set_property_attributes(
            object,
            key,
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
    }
}
