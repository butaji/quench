use super::*;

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
            self.new_block(),
            self.new_block(),
            self.new_block(),
            self.new_block(),
        );
        let slot = self.block_parameter(join, Lane::I64);
        let is_record = self.is_wasm_gc_record(reference);
        self.body.core.builder.set_cold_block(callout);
        self.branch_if(is_record, (checked, &[]), (callout, &[]));
        self.enter(checked);
        let made = self.raw_compare_imm(Relation::NotEqual, base, 0);
        self.branch_if(made, (inline, &[]), (callout, &[]));
        self.enter(inline);
        let payload = self.record_payload(base, reference);
        let address = address(self, payload);
        self.goto(join, &[address]);
        self.enter(callout);
        let address = self.call_leaf(
            crate::compiled::slow_paths::EngineSlowPath::GcFieldSlot,
            &[context, reference, index],
        );
        self.goto(join, &[address]);
        self.enter(join);
        slot
    }
}
