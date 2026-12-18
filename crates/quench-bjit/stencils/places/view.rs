//! A row keeps its machine state in `Places<V>` and its row-specific data in `V`.
//! Shared hooks default to the plain frame. Ordinary views implement `StepView`.
//! Only the direct call frame has a callee record and implements script entry.

use crate::bytecode::{FieldLookup, Register};
use crate::staged::element_rows::ElementView;
use crate::staged::property::PlanSource;
use crate::staged::{Concrete, NoPlans};
use crate::words::S;

/// The answers of a row's frame that differ from `Places`' own (see the module docs). The defaults are `Places`'.
pub(crate) trait View: Sized {
    /// The property plan the frame answers (`PropertyFrame::Plans`).
    type Plans: PlanSource + Copy;
    /// The plan the frame's property operations read (`PropertyFrame::plans`).
    fn plans(&self) -> Self::Plans;

    /// The word `Frame::read` answers for `register` instead of the places.
    #[inline(always)]
    fn read_override(&self, _register: Register) -> Option<u64> {
        None
    }
    /// Whether the frame keeps its Numbers tagged (`NumericFrame::tagged_number_fact`): an int result is its boxed
    /// word, as the interpreter's frame keeps it.
    const TAGGED_NUMBERS: bool = false;
    /// Writes `value` where the view keeps `register` itself (`Frame::write`); `false` where the places keep it.
    #[inline(always)]
    fn write_override(&self, _register: Register, _value: u64) -> bool {
        false
    }
    /// The tagged word `Frame::tagged` answers for `register` instead of the places.
    #[inline(always)]
    fn tagged_override(&self, _register: Register) -> Option<u64> {
        None
    }
    /// The address of the lexical binding the frame names (`GlobalFrame::global_binding`, `global_write`).
    #[inline(always)]
    fn lexical(&self) -> Option<u64> {
        None
    }
    /// The loop entry's view of the array, answered before the places' own proof (`ElementFrame::kept_view`).
    #[inline(always)]
    fn entry_view(&self) -> Option<ElementView<u64>> {
        None
    }
    /// Whether a typed element read delivers the element's Value word (`ElementFrame::typed_values`).
    #[inline(always)]
    fn typed_values(&self) -> bool {
        true
    }
    /// The receiver `this` reads as its property base (`PropertyFrame::field_this`).
    #[inline(always)]
    fn field_this(&self, _s: &S) -> Option<u64> {
        None
    }
    /// A loop entry's field (`PropertyFrame::entry_field`).
    #[inline(always)]
    fn entry_field(&self, _s: &S, _stage: &mut Concrete, _lookup: FieldLookup) -> Option<u64> {
        None
    }
    /// The VM's cached read of the site (`PropertyFrame::field_get_host`).
    #[inline(always)]
    fn field_get_host(
        &self,
        _s: &S,
        _stage: &mut Concrete,
        _object: u64,
        _miss: (),
    ) -> Option<u64> {
        None
    }
    /// The VM's own-field store (`PropertyFrame::field_store_host`).
    #[inline(always)]
    fn field_store_host(
        &self,
        _s: &S,
        _stage: &mut Concrete,
        _object: u64,
        _value: u64,
        _miss: (),
    ) -> Option<()> {
        None
    }
}

/// The row's places as they are: every hook answers `Places`' own.
#[derive(Clone, Copy)]
pub(crate) struct Plain;

impl View for Plain {
    type Plans = NoPlans;

    #[inline(always)]
    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl super::StepView for Plain {}

/// Exact arithmetic over tagged frame words (`TAGGED_NUMBERS = true`), preserving float subtypes.
#[derive(Clone, Copy)]
pub(crate) struct TaggedNumbers;

impl View for TaggedNumbers {
    type Plans = NoPlans;
    const TAGGED_NUMBERS: bool = true;

    #[inline(always)]
    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl super::StepView for TaggedNumbers {}
