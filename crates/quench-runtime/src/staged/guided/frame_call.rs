//! `CallFrame` of the product: the call hooks forward to the inner frame, their words split and
//! rewrapped, the records they pass (`Room`, `Entered`, `Suspending`, `DelegationStep`) mapped too.

use crate::bytecode::Atom;
use super::super::{Guided, GuidedCond, GuidedWord};
use super::GuidedFrame;
use super::words::{
    inner, map_delegation, map_entered, map_room, map_step, map_suspending, top, top_cond, top_fact,
};
use crate::bytecode::{Register, WideInstruction};
use crate::staged::invoke::CallForm;
use crate::staged::plan::{CallEntry, NativeId, WordList};
use crate::staged::{
    CallFrame, DelegationStep, Entered, Invocation, RegisterList, Room, Stage, Step,
};

impl<S: Stage, F: CallFrame<S>> CallFrame<Guided<S>> for GuidedFrame<'_, F> {
    const CALL_FORMS: crate::staged::plan::CallForms = F::CALL_FORMS;

    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, top_cond::<S>;
        mut {
            fn call_registers(&mut self, @stage stage: &mut Guided<S>) -> Option<GuidedWord<S>> => opt_word;
            fn call_method(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word receiver: GuidedWord<S>,
                atom: Atom,
                site: u32,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn call_identity(&mut self, @stage stage: &mut Guided<S>) -> Option<GuidedWord<S>> => opt_word;
            fn call_global(&mut self, @stage stage: &mut Guided<S>) -> Option<GuidedWord<S>> => opt_word;
            fn call_this_bound(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word this: GuidedWord<S>,
                miss: S::Miss,
            ) -> Option<()> => pass;
            fn call_base(&mut self, @stage stage: &mut Guided<S>) -> Option<GuidedWord<S>> => opt_word;
            fn call_receiver(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word constructor: GuidedWord<S>,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn object_test(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word value: GuidedWord<S>,
            ) -> Option<GuidedCond<S>> => opt_cond;
            fn promise_resolve(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word value: GuidedWord<S>,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn call_link(&mut self, @stage stage: &mut Guided<S>, miss: S::Miss) -> Option<()> => pass;
            fn call_result(
                &mut self,
                @stage stage: &mut Guided<S>,
                site: &Invocation,
                @word value: GuidedWord<S>,
            ) -> Option<()> => pass;
            #[cfg(not(stencil_build))]
            fn call_activate(&mut self, @stage stage: &mut Guided<S>, site: &Invocation) -> Option<Self::Control> => pass;
        }
        shared {
            fn call_entry(&self, site: &Invocation) -> CallEntry => pass;
            fn call_list(&self, list: RegisterList) -> Option<&[Register]> => pass;
            fn call_constants(&self, list: WordList) -> Option<&[u64]> => pass;
            fn call_words(&self) -> Option<&[u64]> => pass;
            fn call_fill(&self) -> Option<u16> => pass;
            fn asynchronous(&self) -> Option<bool> => pass;
        }
    }

    fn call_admission(&mut self, stage: &mut Guided<S>) -> Option<(GuidedWord<S>, GuidedWord<S>)> {
        let (first, second) = self.inner.call_admission(stage.inner())?;
        Some((top::<S>(first), top::<S>(second)))
    }
    fn call_room(&mut self, stage: &mut Guided<S>, miss: S::Miss) -> Option<Room<GuidedWord<S>>> {
        self.inner
            .call_room(stage.inner(), miss)
            .map(|room| map_room(room, top::<S>))
    }
    fn call_hand_over(
        &mut self,
        stage: &mut Guided<S>,
        this: GuidedWord<S>,
        room: Room<GuidedWord<S>>,
    ) -> Option<Self::Control> {
        self.inner
            .call_hand_over(stage.inner(), inner::<S>(this), map_room(room, inner::<S>))
    }
    fn call_enter(
        &mut self,
        stage: &mut Guided<S>,
        this: GuidedWord<S>,
        room: Room<GuidedWord<S>>,
    ) -> Option<Entered<GuidedWord<S>, S::Miss>> {
        self.inner
            .call_enter(stage.inner(), inner::<S>(this), map_room(room, inner::<S>))
            .map(|entered| map_entered(entered, top::<S>))
    }
    fn call_settle(
        &mut self,
        stage: &mut Guided<S>,
        site: &Invocation,
        entered: Entered<GuidedWord<S>, S::Miss>,
        room: Room<GuidedWord<S>>,
        value: GuidedWord<S>,
    ) -> Option<()> {
        let entered = map_entered(entered, inner::<S>);
        self.inner.call_settle(
            stage.inner(),
            site,
            entered,
            map_room(room, inner::<S>),
            inner::<S>(value),
        )
    }
    #[cfg(not(stencil_build))]
    fn suspend(
        &mut self,
        stage: &mut Guided<S>,
        suspending: crate::staged::suspend::Suspending<GuidedWord<S>>,
    ) -> Option<Self::Control> {
        self.inner
            .suspend(stage.inner(), map_suspending(suspending, inner::<S>))
    }
    #[cfg(not(stencil_build))]
    fn delegation(
        &mut self,
        stage: &mut Guided<S>,
        step: DelegationStep<GuidedWord<S>>,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(
            self.inner
                .delegation(stage.inner(), map_delegation(step, inner::<S>)),
        )
    }
    #[cfg(not(stencil_build))]
    fn delegation_in_place(
        &mut self,
        stage: &mut Guided<S>,
        step: DelegationStep<GuidedWord<S>>,
        state: Register,
    ) -> Option<Self::Control> {
        self.inner
            .delegation_in_place(stage.inner(), map_delegation(step, inner::<S>), state)
    }
    fn call_native(
        &mut self,
        stage: &mut Guided<S>,
        native: NativeId,
        this: GuidedWord<S>,
        arguments: (GuidedWord<S>, u16),
        miss: S::Miss,
    ) -> Option<Entered<GuidedWord<S>, S::Miss>> {
        let arguments = (inner::<S>(arguments.0), arguments.1);
        self.inner
            .call_native(stage.inner(), native, inner::<S>(this), arguments, miss)
            .map(|entered| map_entered(entered, top::<S>))
    }
    fn call_helper(
        &mut self,
        stage: &mut Guided<S>,
        site: &Invocation,
        direct: Option<GuidedWord<S>>,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .call_helper(stage.inner(), site, direct.map(inner::<S>))
            .map(top::<S>)
    }
    #[cfg(not(stencil_build))]
    fn call_general(
        &mut self,
        form: CallForm,
        instruction: WideInstruction,
        pc: usize,
    ) -> Option<Step<GuidedWord<S>, Self::Control>> {
        self.inner
            .call_general(form, instruction, pc)
            .map(|step| map_step(step, top::<S>))
    }
}
