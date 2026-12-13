//! The store gate's word as the u-jit emits it: the I8 a staged barrier test answers over the dispatch payload's
//! store-watch word (`Stage::store_gate`, `Stage::held_store_gate`).

use super::*;
use crate::compiled::emit_machine::raw_slots;
use quench_runtime::staged::{emitted_words, machine::Lane};

impl Emit<'_, '_> {
    /// The I8 gate the staged `test` answers over the dispatch payload's store-watch word: 1 where it continues,
    /// 0 where it leaves (at a cold block); 0 for a stage with no payload.
    pub(super) fn gate_word(
        &mut self,
        test: impl FnOnce(&mut Self, ir::Value, usize, ir::Block) -> Option<()>,
    ) -> ir::Value {
        let Some(payload) = self.gate else {
            let zero = emitted_words::constant(self, Lane::I64, 0);
            return self.ult(zero, zero);
        };
        let (logged, join) = (emitted_words::new_block(self), emitted_words::new_block(self));
        raw_slots::mark_cold(self, logged);
        let open = emitted_words::block_parameter(self, join, Lane::I8);
        let watch = std::mem::offset_of!(super::super::super::JsStepDispatch, head.store_watch);
        test(self, payload, watch, logged).expect("an Emit guard always continues");
        let yes = emitted_words::constant(self, Lane::I8, 1);
        emitted_words::goto(self, join, &[yes]);
        raw_slots::switch_open(self, logged);
        let no = emitted_words::constant(self, Lane::I8, 0);
        emitted_words::goto(self, join, &[no]);
        raw_slots::switch_open(self, join);
        open
    }

    /// The I8 gate of `held_store_gate`: the barrier test over a value the slot holds, with no
    /// payload giving the closed answer.
    pub(super) fn held_value_gate(
        &mut self,
        space: quench_runtime::staged::StagedRecordSpace,
        record_id: ir::Value,
        value: ir::Value,
    ) -> ir::Value {
        let Some(payload) = self.gate else {
            return self.ult(record_id, record_id);
        };
        let (logged, join) = (emitted_words::new_block(self), emitted_words::new_block(self));
        raw_slots::mark_cold(self, logged);
        let open = emitted_words::block_parameter(self, join, Lane::I8);
        let clear = self.counts_clear(payload);
        emit_js_guard(self.builder, clear, logged);
        quench_runtime::staged::barrier::value_unlogged(
            self,
            payload,
            super::super::super::store_mark_list(space),
            record_id,
            value,
            logged,
        )
        .expect("an Emit guard always continues");
        let yes = emitted_words::constant(self, Lane::I8, 1);
        emitted_words::goto(self, join, &[yes]);
        raw_slots::switch_open(self, logged);
        let no = emitted_words::constant(self, Lane::I8, 0);
        emitted_words::goto(self, join, &[no]);
        raw_slots::switch_open(self, join);
        open
    }
}
