use super::*;
use crate::compiled::emit_machine::raw_wasm_stages::cold_block;
use quench_runtime::staged::emitted_words;

impl Emitter<'_, '_> {
    /// The address of a field of `reference`, a Wasm GC record: `address` gives it from the record's
    /// payload, inline where the record range is made (`base` nonzero) and the reference names a
    /// record; otherwise the `field_slot` callout answers.
    pub(in super::super) fn record_slot(
        &mut self,
        reference: ir::Value,
        index: ir::Value,
        address: impl FnOnce(&mut Self, ir::Value) -> ir::Value,
    ) -> ir::Value {
        let context = self.body.core.context;
        let base = self.gc_record_base();
        let (checked, inline, callout, join) = (
            emitted_words::new_block(self),
            emitted_words::new_block(self),
            emitted_words::new_block(self),
            emitted_words::new_block(self),
        );
        let slot = emitted_words::block_parameter(self, join, Lane::I64);
        let is_record = self.is_wasm_gc_record(reference);
        cold_block(self, callout);
        emitted_words::branch_if(self, is_record, (checked, &[]), (callout, &[]));
        emitted_words::enter(self, checked);
        let made = emitted_words::compare_imm(self, Relation::NotEqual, base, 0);
        emitted_words::branch_if(self, made, (inline, &[]), (callout, &[]));
        emitted_words::enter(self, inline);
        let payload = self.record_payload(base, reference);
        let address = address(self, payload);
        emitted_words::goto(self, join, &[address]);
        emitted_words::enter(self, callout);
        let address = emitted_words::call_leaf(
            self,
            crate::compiled::slow_paths::EngineSlowPath::GcFieldSlot,
            &[context, reference, index],
        );
        emitted_words::goto(self, join, &[address]);
        emitted_words::enter(self, join);
        slot
    }
}
