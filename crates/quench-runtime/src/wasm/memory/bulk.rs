use crate::wasm::unsupported::WasmUnsupported;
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
            crate::Diagnostic::unsupported(self.name, WasmUnsupported::MemoryOutOfBounds)
        })?;
        if self.path == super::super::Reachability::Dead {
            return Ok(true);
        }
        let length = self.pop()?;
        let input = self.pop()?;
        let output = self.pop()?;
        let depth = self.depth;
        // Keep the consumed three operands intact while loading heap bindings.
        self.depth = length.raw() + 1;
        let memory = self.memory_binding(destination)?;
        let source = self.bulk_source(bulk, source, input)?;
        let emission = match bulk {
            BulkOperator::Init => wasm_emit::memory_init(memory, source, length, output, input),
            BulkOperator::Transfer => wasm_emit::memory_copy(memory, source, length, output, input),
            BulkOperator::Fill => wasm_emit::memory_fill(memory, input, length, output),
        };
        self.emit_emission(emission)?;
        self.depth = depth;
        Ok(true)
    }
}

impl super::super::Lowering<'_> {
    /// The bulk operator, its destination memory and its source (a data segment or a memory),
    /// when `operator` is one of the bulk operators that move or fill bytes.
    fn bulk_operands(
        &self,
        operator: &wasmparser::Operator<'_>,
    ) -> Result<Option<(BulkOperator, u32, Option<u32>)>, crate::Diagnostic> {
        Ok(match *operator {
            wasmparser::Operator::MemoryInit { data_index, mem } => {
                self.data_slot(data_index)?;
                Some((BulkOperator::Init, mem, Some(data_index)))
            }
            wasmparser::Operator::MemoryCopy { dst_mem, src_mem } => {
                self.memories.get(src_mem as usize).ok_or_else(|| {
                    crate::Diagnostic::unsupported(self.name, WasmUnsupported::MemoryOutOfBounds)
                })?;
                Some((BulkOperator::Transfer, dst_mem, Some(src_mem)))
            }
            wasmparser::Operator::MemoryFill { mem } => Some((BulkOperator::Fill, mem, None)),
            _ => None,
        })
    }

    /// The register a bulk operation reads: a data segment's instance binding, another memory's
    /// binding, or the fill value.
    fn bulk_source(
        &mut self,
        bulk: BulkOperator,
        source: Option<u32>,
        input: Register,
    ) -> Result<Register, crate::Diagnostic> {
        match (bulk, source) {
            (BulkOperator::Init, Some(index)) => {
                self.instance_binding(usize::from(self.data_slot(index)?))
            }
            (_, Some(index)) => self.memory_binding(index),
            (_, None) => Ok(input),
        }
    }
}

/// The bulk memory operators that share one operand shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BulkOperator {
    Init,
    Transfer,
    Fill,
}
