//! The store gate's word as the u-jit emits it: the I8 a staged barrier test answers over the dispatch payload's
//! store-watch word (`Stage::store_gate`, `Stage::held_store_gate`).

use super::*;
use quench_runtime::staged::{emitted_words, machine::Lane};

impl Emit<'_, '_> {
    /// The I8 gate the staged `test` answers over the dispatch payload's store-watch word: 1 where it continues,
    /// 0 where it leaves (at a cold block); 0 for a stage with no payload.
    pub(super) fn gate_word(
        &mut self,
        test: impl FnOnce(&mut Self, ir::Value, usize, ir::Block) -> Option<()>,
    ) -> ir::Value {
        let Some(payload) = self.gate else {
            let zero = emitted_words::constant(self.machine(), Lane::I64, 0);
            return self.ult(zero, zero);
        };
        let (logged, join) = (self.builder.create_block(), self.builder.create_block());
        self.builder.set_cold_block(logged);
        let open = self.builder.append_block_param(join, types::I8);
        let watch = std::mem::offset_of!(super::super::super::JsStepDispatch, head.store_watch);
        test(self, payload, watch, logged).expect("an Emit guard always continues");
        let yes = emitted_words::constant(self.machine(), Lane::I8, 1);
        emitted_words::goto(self.machine(), join, &[yes]);
        self.builder.switch_to_block(logged);
        let no = emitted_words::constant(self.machine(), Lane::I8, 0);
        emitted_words::goto(self.machine(), join, &[no]);
        self.builder.switch_to_block(join);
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
        let (logged, join) = (self.builder.create_block(), self.builder.create_block());
        self.builder.set_cold_block(logged);
        let open = self.builder.append_block_param(join, types::I8);
        if !self.counts_clear_proven {
            let clear = self.counts_clear(payload);
            emit_js_guard(self.builder, clear, logged);
        }
        quench_runtime::staged::barrier::value_unlogged(
            self,
            payload,
            super::super::super::store_mark_list(space),
            record_id,
            value,
            logged,
        )
        .expect("an Emit guard always continues");
        let yes = emitted_words::constant(self.machine(), Lane::I8, 1);
        emitted_words::goto(self.machine(), join, &[yes]);
        self.builder.switch_to_block(logged);
        let no = emitted_words::constant(self.machine(), Lane::I8, 0);
        emitted_words::goto(self.machine(), join, &[no]);
        self.builder.switch_to_block(join);
        open
    }
}
