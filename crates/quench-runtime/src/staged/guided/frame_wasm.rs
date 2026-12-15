//! `WasmFrame`, `PrologueFrame` and `IterationFrame` of the product. A Wasm register a hook writes
//! is defined in its own representation, so its slot is left at TOP.

use super::super::{Guided, GuidedWord};
use super::GuidedFrame;
use super::words::{inner, map_in_place, top};
use crate::bytecode::Register;
use crate::staged::call_iteration::IterationFrame;
use crate::staged::call_iteration::{InPlace, StepAtoms};
use crate::staged::wasm::V128_BYTES;
use crate::staged::{Constant, PrologueFrame, Stage, WasmFrame, WasmRep};

impl<S: Stage, F: WasmFrame<S>> WasmFrame<Guided<S>> for GuidedFrame<'_, F> {
    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, super::words::top_cond::<S>;
        mut {
            fn wasm_read(
                &mut self,
                @stage stage: &mut Guided<S>,
                register: Register,
                rep: WasmRep,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn raw_read(&mut self, @stage stage: &mut Guided<S>, register: Register) -> Option<GuidedWord<S>> => opt_word;
            fn wasm_global_load(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word binding: GuidedWord<S>,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn wasm_global_store(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word binding: GuidedWord<S>,
                @word value: GuidedWord<S>,
            ) -> Option<()> => pass;
            fn wasm_instance_slot(&mut self, @stage stage: &mut Guided<S>, slot: u32) -> Option<GuidedWord<S>> => opt_word;
            fn vector(&mut self, @stage stage: &mut Guided<S>, register: Register) -> Option<[u8; V128_BYTES]> => pass;
            fn vector_constant(
                &mut self,
                @stage stage: &mut Guided<S>,
                constant: Constant,
            ) -> Option<[u8; V128_BYTES]> => pass;
            fn direct_memory(&mut self) -> Option<&mut [u8]> => pass;
            fn wasm_memory(
                &mut self,
                @stage stage: &mut Guided<S>,
                register: Register,
            ) -> Option<(&mut [u8], bool)> => pass;
            fn wasm_memory_page_bits(&mut self, @stage stage: &mut Guided<S>, register: Register) -> Option<u32> => pass;
        }
        shared {}
    }

    fn wasm_write(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        word: GuidedWord<S>,
        rep: WasmRep,
    ) -> Option<GuidedWord<S>> {
        let written = self
            .inner
            .wasm_write(stage.inner(), register, inner::<S>(word), rep);
        self.define_slot(register);
        written.map(top::<S>)
    }
    fn raw_write(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        word: GuidedWord<S>,
    ) -> Option<GuidedWord<S>> {
        let written = self
            .inner
            .raw_write(stage.inner(), register, inner::<S>(word));
        self.define_slot(register);
        written.map(top::<S>)
    }
    fn set_vector(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        bytes: [u8; V128_BYTES],
    ) -> Option<GuidedWord<S>> {
        let written = self.inner.set_vector(stage.inner(), register, bytes);
        self.define_slot(register);
        written.map(top::<S>)
    }
}

impl<S: Stage, F: PrologueFrame<S>> PrologueFrame<Guided<S>> for GuidedFrame<'_, F> {
    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, super::words::top_cond::<S>;
        mut {
            fn tier_prologue(
                &mut self,
                @stage stage: &mut Guided<S>,
                function: u32,
                parameters: u16,
            ) -> Option<Self::Control> => pass;
            fn body_entry(
                &mut self,
                @stage stage: &mut Guided<S>,
                function: u32,
                binds_this: bool,
            ) -> Option<Self::Control> => pass;
        }
        shared {}
    }
}

impl<S: Stage, F: IterationFrame<S>> IterationFrame<Guided<S>> for GuidedFrame<'_, F> {
    type Control = <F as IterationFrame<S>>::Control;

    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, super::words::top_cond::<S>;
        mut {
            fn window(&mut self, @stage stage: &mut Guided<S>) -> GuidedWord<S> => word;
            fn atoms(&mut self) -> StepAtoms => pass;
            fn continues(&mut self, yielded: bool) -> <F as IterationFrame<S>>::Control => pass;
        }
        shared {}
    }

    fn register(&mut self, stage: &mut Guided<S>, register: Register) -> GuidedWord<S> {
        (
            self.inner.register(stage.inner(), register),
            self.slot_value(register),
        )
    }
    fn step_in_place(
        &mut self,
        stage: &mut Guided<S>,
        method: GuidedWord<S>,
        iterator: GuidedWord<S>,
    ) -> Option<InPlace<GuidedWord<S>>> {
        self.inner
            .step_in_place(stage.inner(), inner::<S>(method), inner::<S>(iterator))
            .map(|in_place| map_in_place(in_place, top::<S>))
    }
}
