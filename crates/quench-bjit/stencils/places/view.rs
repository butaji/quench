//! The hooks a row's frame answers apart from `Places`. `Places<V>` is the one frame of a stencil row: each
//! frame trait is one impl on it, and where a row's frame differed (a loop entry's view of an array, a
//! property plan, a direct call's record) that impl calls the view's hook. Every hook defaults to `Places`'
//! own answer, so `Plain` is a row's places as they are. A view holds the row's data; the places' machine
//! state is passed in as `s`, so the frame's fields stay disjoint.

use crate::bytecode::{FieldLookup, Register};
use crate::staged::element_rows::ElementView;
use crate::staged::invoke::{Entered, Room};
use crate::staged::plan::WordList;
use crate::staged::property::PlanSource;
use crate::staged::{CallEntry, Concrete, Invocation, NoPlans};
use crate::words::S;

/// The answers of a row's frame that differ from `Places`' own (see the module docs). The defaults are `Places`'.
pub(crate) trait View: Sized {
    /// The forms the direct call hooks of this view can select (`CallFrame::CALL_FORMS`).
    const CALL_FORMS: crate::staged::plan::CallForms = crate::staged::plan::CallForms::General;
    /// The property plan the frame answers (`PropertyFrame::Plans`).
    type Plans: PlanSource + Copy;
    /// The plan the frame's property operations read (`PropertyFrame::plans`).
    fn plans(&self) -> Self::Plans;

    /// The frame's type-level call facts (`CallFrame`'s consts).
    const NATIVE_CALLEES: bool = true;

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
    /// The base of the caller's register file (`CallFrame::call_registers`).
    #[inline(always)]
    fn call_registers(&self, s: &S) -> Option<u64> {
        Some(s.frame as u64)
    }
    /// How the call of `site` reaches its callee (`CallFrame::call_entry`).
    #[inline(always)]
    fn call_entry(&self, _site: &Invocation) -> CallEntry {
        CallEntry::Helper
    }
    #[inline(always)]
    fn call_constants(&self, _list: WordList) -> Option<&[u64]> {
        None
    }
    #[inline(always)]
    fn call_words(&self) -> Option<&[u64]> {
        None
    }
    #[inline(always)]
    fn call_fill(&self) -> Option<u16> {
        None
    }
    #[inline(always)]
    fn call_identity(&self, _stage: &mut Concrete) -> Option<u64> {
        None
    }
    #[inline(always)]
    fn call_global(&self, _stage: &mut Concrete) -> Option<u64> {
        None
    }
    #[inline(always)]
    fn call_this_bound(&self, _stage: &mut Concrete, _this: u64, _miss: ()) -> Option<()> {
        Some(())
    }
    #[inline(always)]
    fn call_room(&mut self, _s: &S, _stage: &mut Concrete, _miss: ()) -> Option<Room<u64>> {
        None
    }
    #[inline(always)]
    fn call_enter(
        &mut self,
        _s: &S,
        _stage: &mut Concrete,
        _this: u64,
        _room: Room<u64>,
    ) -> Option<Entered<u64, ()>> {
        None
    }
    #[inline(always)]
    fn call_settle(
        &mut self,
        _s: &S,
        _stage: &mut Concrete,
        _site: &Invocation,
        _entered: Entered<u64, ()>,
        _room: Room<u64>,
        _value: u64,
    ) -> Option<()> {
        None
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
