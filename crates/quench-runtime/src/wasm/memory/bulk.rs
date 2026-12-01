use super::*;

impl super::super::Lowering<'_> {
    pub(super) fn bulk_memory_operator(
        &mut self,
        operator: &wasmparser::Operator<'_>,
    ) -> Result<bool, crate::Diagnostic> {
        if let wasmparser::Operator::DataDrop { data_index } = *operator {
            let slot = self.data_slot(data_index)?;
            self.drop_instance_binding(slot)?;
            return Ok(true);
        }
        let Some((bulk, destination, source)) = self.bulk_operands(operator)? else {
            return Ok(false);
        };
        self.memories.get(destination as usize).ok_or_else(|| {
            crate::Diagnostic::unsupported(self.name, "Wasm memory out of bounds")
        })?;
        if self.path == super::super::Reachability::Dead {
            return Ok(true);
        }
        let length = self.pop()?;
        let input = self.pop()?;
        let output = self.pop()?;
        let depth = self.depth;
        // Keep the consumed three operands intact while loading heap bindings.
        self.depth = length + 1;
        let memory = self.memory_binding(destination)?;
        let source = self.bulk_source(bulk, source, input)?;
        let emission = match bulk {
            BulkOperator::Init => wasm_emit::memory_init(memory, source, length, output, input),
            BulkOperator::Transfer => {
                wasm_emit::memory_copy(memory, source, length, output, input)
            }
            BulkOperator::Fill => wasm_emit::memory_fill(memory, input, length, output),
        };
        self.emit_emission(emission)?;
        self.depth = depth;
        Ok(true)
    }
}
