//! Spilling a table call's arguments and taking its result (`wasm_table_stage`).

use super::*;

impl Emitter<'_, '_> {
    /// A stack slot of `words` words.
    pub(super) fn words_slot(&mut self, words: usize) -> ir::StackSlot {
        self.body
            .core
            .builder
            .create_sized_stack_slot(ir::StackSlotData::new(
                ir::StackSlotKind::ExplicitSlot,
                (words * WORD) as u32,
                WORD.trailing_zeros() as u8,
            ))
    }

    /// The word `offset` words from `address`.
    pub(super) fn load_word_at(&mut self, address: ir::Value, offset: usize) -> ir::Value {
        self.load_word(quench_runtime::staged::machine::Staged::hand_emit(),
            Width::I64,
            MemFlagsData::trusted(),
            address,
            (offset * WORD) as i32,
        )
    }

    /// Stores the call window's arguments, a word each, in a slot with one word more for the
    /// result: the addresses of the arguments and of the result.
    pub(super) fn spill_arguments(
        &mut self,
        instruction: WideInstruction,
        signature: &quench_runtime::WasmSignature,
    ) -> (ir::Value, ir::Value) {
        let slot = self.words_slot(signature.params.len() + 1);
        let window = instruction.call_window();
        for (offset, ty) in signature.params.iter().enumerate() {
            let kind = Kind::of(*ty).expect("planned");
            let value = self.read(window.base + offset as u16, kind);
            let value = match kind {
                Kind::I32 => self.convert(Conversion::ExtendI32Unsigned, value),
                Kind::I64 | Kind::Reference => value,
            };
            let address = self.slot_address(quench_runtime::staged::machine::Staged::hand_emit(), slot, (offset * WORD) as i32);
            self.store_word(quench_runtime::staged::machine::Staged::hand_emit(), MemFlagsData::trusted(), value, address, 0);
        }
        let result = (signature.params.len() * WORD) as i32;
        let args = self.slot_address(quench_runtime::staged::machine::Staged::hand_emit(), slot, 0);
        let out = self.slot_address(quench_runtime::staged::machine::Staged::hand_emit(), slot, result);
        (args, out)
    }

    /// The call through the VM's callout, which resolves the table's element again, checks it
    /// and runs it wherever it lives: its status.
    pub(super) fn call_through_vm(
        &mut self,
        pc: usize,
        table: u32,
        signature_index: u32,
        row: ir::Value,
        (args, out): (ir::Value, ir::Value),
    ) -> ir::Value {
        let site = self
            .reference_site_ids
            .binary_search_by_key(&pc, |(site_pc, _)| *site_pc)
            .ok()
            .map(|index| self.reference_site_ids[index].1)
            .expect("compiled indirect call has a cache site id");
        let offset = if self.diagnostics_enabled {
            CONTEXT_CALL_REFERENCE_DIAGNOSTIC
        } else {
            CONTEXT_CALL_REFERENCE
        };
        let context = self.body.core.context;
        let target = self.entry_target(quench_runtime::staged::machine::Staged::hand_emit(),
            crate::compiled::slow_paths::EngineEntry::WasmTableCallOut,
            invariant(),
            context,
            offset,
        );
        let table = self.constant(Width::I64, i64::from(table));
        let signature_index = self.constant(Width::I64, i64::from(signature_index));
        let site = self.constant(Width::I64, site as i64);
        let roots = self.root();
        let status = self.call_words(quench_runtime::staged::machine::Staged::hand_emit(),
            target,
            &[context, table, row, signature_index, site, args, out],
        );
        self.unroot(roots);
        status
    }

    /// The bits of the call's result that `out` holds: 0 where the signature has none.
    pub(super) fn result_bits(
        &mut self,
        signature: &quench_runtime::WasmSignature,
        out: ir::Value,
    ) -> ir::Value {
        if signature.results.is_empty() {
            return self.constant(Width::I64, 0);
        }
        self.load_word_at(out, 0)
    }

    /// Writes the call's result, whose word of bits is `bits`, to the call's register.
    pub(super) fn take_result(
        &mut self,
        instruction: WideInstruction,
        signature: &quench_runtime::WasmSignature,
        bits: ir::Value,
    ) {
        let destination = instruction.result_register();
        let Some(ty) = signature.results.first() else {
            self.write_constant(destination, Kind::I32, 0);
            return;
        };
        let kind = Kind::of(*ty).expect("planned");
        let value = match kind {
            Kind::I32 => self.convert(Conversion::WrapI64, bits),
            Kind::I64 | Kind::Reference => bits,
        };
        self.write(destination, kind, value);
    }
}
