//! The call protocol's frame hooks for a row's places (`staged::invoke::CallFrame`). The direct
//! call row (`call_rows.rs`) runs its callee identity, receiver binding and admission through
//! `staged::protocol`, and reads the caller's register file through this impl, so a row's frame
//! answers the file's base where the protocol's windows and registers live. The direct row's view
//! (`direct_frame.rs`) answers the rest: its record's plan, admission, entry and settle. The native
//! frame push and the entry call are the row's own code, since the body call is a `call reg` only a
//! `call_*` row may make.

use crate::places::{Places, View};
use crate::staged::invoke::{Entered, Room};
use crate::staged::plan::WordList;
use crate::staged::{CallEntry, CallFrame, Concrete, Invocation};

impl<V: View> CallFrame<Concrete> for Places<V> {
    const NATIVE_CALLEES: bool = V::NATIVE_CALLEES;
    const THIS_PATHS: bool = V::THIS_PATHS;
    const METHOD_CALLEES: bool = V::METHOD_CALLEES;

    #[inline(always)]
    fn call_entry(&self, site: &Invocation) -> CallEntry {
        self.view.call_entry(site)
    }

    /// The caller's register file: the frame word the row was entered with, where the view has one.
    #[inline(always)]
    fn call_registers(&mut self, _stage: &mut Concrete) -> Option<u64> {
        self.view.call_registers(&self.s)
    }

    #[inline(always)]
    fn call_constants(&self, list: WordList) -> Option<&[u64]> {
        self.view.call_constants(list)
    }

    #[inline(always)]
    fn call_words(&self) -> Option<&[u64]> {
        self.view.call_words()
    }

    #[inline(always)]
    fn call_fill(&self) -> Option<u16> {
        self.view.call_fill()
    }

    #[inline(always)]
    fn call_identity(&mut self, stage: &mut Concrete) -> Option<u64> {
        self.view.call_identity(stage)
    }

    #[inline(always)]
    fn call_global(&mut self, stage: &mut Concrete) -> Option<u64> {
        self.view.call_global(stage)
    }

    #[inline(always)]
    fn call_this_bound(&mut self, stage: &mut Concrete, this: u64, miss: ()) -> Option<()> {
        self.view.call_this_bound(stage, this, miss)
    }

    #[inline(always)]
    fn call_room(&mut self, stage: &mut Concrete, miss: ()) -> Option<Room<u64>> {
        self.view.call_room(&self.s, stage, miss)
    }

    #[inline(always)]
    fn call_enter(
        &mut self,
        stage: &mut Concrete,
        this: u64,
        room: Room<u64>,
    ) -> Option<Entered<u64, ()>> {
        self.view.call_enter(&self.s, stage, this, room)
    }

    #[inline(always)]
    fn call_settle(
        &mut self,
        stage: &mut Concrete,
        site: &Invocation,
        entered: Entered<u64, ()>,
        room: Room<u64>,
        value: u64,
    ) -> Option<()> {
        self.view.call_settle(&self.s, stage, site, entered, room, value)
    }
}
