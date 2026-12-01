use super::*;

impl Lowering<'_, '_> {
    /// The entry value of the unwritten register `register`, which holds it at either start, in the file.
    pub(super) fn register_entry_bits(&mut self, register: usize) -> ir::Value {
        let base = self.values.registers_base;
        self.raw_load(
            Lane::I64,
            regions::frame(),
            base,
            register_offset(register as Register),
        )
    }

    /// The receiver's object record, guarded to be present: `exit` when it is not.
    pub(super) fn receiver_record(
        &mut self,
        receiver: &LaneReceiver,
        exit: ir::Block,
    ) -> ObjectRecord {
        // emit_lane_receiver already owns family/range/base admission.
        let record = self.builder.use_var(receiver.object);
        let present = self.raw_compare_imm(Relation::NotEqual, record, 0);
        emit_js_guard(&mut self.builder, present, exit);
        ObjectRecord::Address(record)
    }
}
