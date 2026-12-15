//! Scalar and addressed memory accesses: a direct access through the memory's binding
//! register, or an access through an effective address the operand computes.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;

impl super::super::Lowering<'_> {
    /// A scalar access the direct opcode addresses through the memory's binding register.
    pub(super) fn direct_memory_operator(
        &mut self,
        operator: &wasmparser::Operator<'_>,
    ) -> Result<bool, crate::Diagnostic> {
        let Some((op, memarg)) = direct_access(operator) else {
            return Ok(false);
        };
        let Some(&Some(memory)) = self.memory_registers.get(memarg.memory as usize) else {
            return Ok(false);
        };
        if self.path == super::super::Reachability::Dead {
            return Ok(true);
        }
        let offset = u32::try_from(memarg.offset).map_err(|_| {
            crate::Diagnostic::unsupported(self.name, WasmUnsupported::Memory32OffsetOutOfRange)
        })?;
        if MemoryStore::from_direct_op(op).is_some() {
            let value = self.pop()?;
            let address = self.pop()?;
            self.emit(op, value, memory, address, offset)?;
        } else {
            let address = self.pop()?;
            let result = self.push()?;
            self.emit(op, result, memory, address, offset)?;
            self.produced(result);
        }
        Ok(true)
    }

    /// A scalar or lane access through an effective address, loaded from the memory's binding.
    pub(super) fn addressed_memory_operator(
        &mut self,
        operator: &wasmparser::Operator<'_>,
    ) -> Result<bool, crate::Diagnostic> {
        let Some((direction, selector, arg, lane)) = access_operator(operator) else {
            return Ok(false);
        };
        self.memories.get(arg.memory as usize).ok_or_else(|| {
            crate::Diagnostic::unsupported(self.name, WasmUnsupported::MemoryOutOfBounds)
        })?;
        if self.path == super::super::Reachability::Dead {
            return Ok(true);
        }
        let (value, address, depth) = self.pop_addressed_operands(direction, lane.is_some())?;
        let memory = self.memory_binding(arg.memory)?;
        let effective = self.effective_address(address, memory, arg.offset)?;
        let operands = AddressedAccess {
            direction,
            selector,
            value,
            address,
            memory,
            effective,
        };
        self.emit_addressed_access(operands, lane)?;
        self.depth = depth;
        if direction == Direction::Load {
            self.push()?;
        }
        Ok(true)
    }

    /// The stored or lane value an addressed access pops (when it has one), its address, and
    /// the depth to restore after the access. The consumed registers stay reserved until both
    /// operands have been read.
    fn pop_addressed_operands(
        &mut self,
        direction: Direction,
        lane: bool,
    ) -> Result<(Option<Register>, Register, u16), crate::Diagnostic> {
        let value = if direction == Direction::Store || lane {
            Some(self.pop()?)
        } else {
            None
        };
        let address = self.pop()?;
        let depth = self.depth;
        self.depth = address.raw()
            + if value.is_some() {
                OPERAND_DEPTH_WITH_VALUE
            } else {
                1
            };
        Ok((value, address, depth))
    }

    /// Pushes the effective address of an access: `address` plus the memarg's `offset`, both
    /// relative to the memory's binding.
    fn effective_address(
        &mut self,
        address: Register,
        memory: Register,
        offset: u64,
    ) -> Result<Register, crate::Diagnostic> {
        let effective = self.push()?;
        let offset = self.scalar_constant(WasmValue::I64(offset as i64))?;
        self.emit_emission(wasm_emit::memory_address(
            effective, address, memory, offset,
        ))?;
        Ok(effective)
    }

    /// The access of an addressed operand: a scalar access, or a lane access when `lane` names one.
    fn emit_addressed_access(
        &mut self,
        operands: AddressedAccess,
        lane: Option<(super::super::simd::SimdOperator, u8)>,
    ) -> Result<(), crate::Diagnostic> {
        let AddressedAccess {
            direction,
            selector,
            value,
            address,
            memory,
            effective,
        } = operands;
        let Some((lane_op, lane)) = lane else {
            let target = value.unwrap_or(address);
            let emission = match direction {
                Direction::Load => wasm_emit::memory_load(target, memory, effective, selector),
                Direction::Store => wasm_emit::memory_store(target, memory, effective, selector),
            };
            return self.emit_emission(emission);
        };
        let vector = value.expect("lane access vector operand");
        let access = LaneAccess {
            direction,
            lane_op,
            lane,
            selector,
            address,
            vector,
            memory,
            effective,
        };
        self.simd_lane_memory_access(access)
    }
}
