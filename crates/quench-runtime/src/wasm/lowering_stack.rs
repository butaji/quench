//! The lowering's operand stack: registers, aliases of constants and locals, and fused producers.

use super::lowering_operator::numeric_operator;
use super::*;

impl Lowering<'_> {
    /// The register the prologue loads `global`'s binding into, if the body accesses it.
    #[inline]
    pub(super) fn global_register(&self, global: u32) -> Option<Register> {
        let at = self
            .global_registers
            .binary_search_by_key(&global, |&(used, _)| used)
            .ok()?;
        Some(self.global_registers[at].1)
    }

    pub(super) fn emit(
        &mut self,
        op: Op,
        a: Register,
        b: Register,
        c: Register,
        imm: u32,
    ) -> Result<(), Diagnostic> {
        let instruction = match Instr::try_new(op, a.raw(), b.raw(), c.raw(), imm) {
            Some(instruction) => instruction,
            None => {
                let marker = Instr::wide(self.wide.len())
                    .ok_or_else(|| Diagnostic::unsupported(self.name, "Wasm residual too large"))?;
                self.wide.push(WideInstruction::new(op, a.raw(), b.raw(), c.raw(), imm));
                marker
            }
        };
        self.code.push(instruction);
        Ok(())
    }

    /// Emits `instruction` through the lowering's one instruction buffer (`Lowering::emit`).
    #[inline]
    pub(super) fn emit_emission(&mut self, instruction: Emission) -> Result<(), Diagnostic> {
        self.emit(
            instruction.op,
            instruction.a,
            instruction.b,
            instruction.c,
            instruction.imm,
        )
    }

    pub(super) fn push(&mut self) -> Result<Register, Diagnostic> {
        let position = self.depth;
        if position > crate::bytecode::REGISTER_MASK {
            return Err(Diagnostic::unsupported(
                self.name,
                "Wasm operand stack exceeds register layout",
            ));
        }
        self.depth = self
            .depth
            .checked_add(1)
            .ok_or_else(|| Diagnostic::unsupported(self.name, "Wasm operand stack too large"))?;
        self.registers = self.registers.max(self.depth);
        let register = Register::from_raw(position);
        if let Some(alias) = self.aliases.get_mut(register.index()) {
            *alias = None;
        }
        Ok(register)
    }

    /// Pop the operand register an operator reads: a local register while the
    /// position still aliases that local, otherwise the position's own register.
    pub(super) fn pop(&mut self) -> Result<Register, Diagnostic> {
        let position = self.pop_position()?;
        match self.take_alias(position) {
            Some(Alias::Local(local)) => Ok(local),
            Some(Alias::I32(value)) => {
                self.load_i32(position, value)?;
                Ok(position)
            }
            Some(Alias::I64(value)) => {
                self.load_scalar(position, WasmValue::I64(i64::from(value)))?;
                Ok(position)
            }
            None => Ok(position),
        }
    }

    #[inline]
    pub(super) fn take_alias(&mut self, position: Register) -> Option<Alias> {
        self.aliases
            .get_mut(position.index())
            .and_then(Option::take)
    }

    /// The constant on the operand-stack top, while it is still unmaterialized.
    #[inline]
    pub(super) fn top_i32_constant(&self) -> Option<i32> {
        match self.top_alias()? {
            Alias::I32(value) => Some(value),
            _ => None,
        }
    }

    /// The small i64 constant on the operand-stack top, while it is still unmaterialized.
    #[inline]
    pub(super) fn top_i64_constant(&self) -> Option<i16> {
        match self.top_alias()? {
            Alias::I64(value) => Some(value),
            _ => None,
        }
    }

    #[inline]
    pub(super) fn top_alias(&self) -> Option<Alias> {
        let top = usize::from(self.depth.checked_sub(1)?);
        match self.aliases.get(top) {
            Some(Some(alias)) if self.depth > self.control_base().raw() => Some(*alias),
            _ => None,
        }
    }

    pub(super) fn pop_position(&mut self) -> Result<Register, Diagnostic> {
        if self.depth <= self.control_base().raw() {
            return Err(Diagnostic::unsupported(
                self.name,
                "Wasm operand stack underflow",
            ));
        }
        self.depth = self
            .depth
            .checked_sub(1)
            .ok_or_else(|| Diagnostic::unsupported(self.name, "Wasm operand stack underflow"))?;
        Ok(Register::from_raw(self.depth))
    }

    /// Copy every aliased operand-stack position into its own register, so
    /// operators that address positions directly observe ordinary values.
    pub(super) fn materialize_aliases(&mut self) -> Result<(), Diagnostic> {
        self.aliases.truncate(usize::from(self.depth));
        for position in 0..self.aliases.len() {
            match self.aliases[position].take() {
                Some(Alias::Local(local)) => self.emit_emission(wasm_emit::move_register(
                    Register::from_raw(position as u16),
                    local,
                ))?,
                Some(Alias::I32(value)) => {
                    self.load_i32(Register::from_raw(position as u16), value)?
                }
                Some(Alias::I64(value)) => self.load_scalar(
                    Register::from_raw(position as u16),
                    WasmValue::I64(i64::from(value)),
                )?,
                None => {}
            }
        }
        Ok(())
    }

    /// Operators that address the operand stack only through push/pop, so an
    /// aliased operand may be read directly from its local register.
    pub(super) fn reads_aliases(&self, operator: &Operator<'_>) -> bool {
        matches!(
            operator,
            Operator::LocalGet { .. }
                | Operator::LocalSet { .. }
                | Operator::LocalTee { .. }
                | Operator::Drop
                | Operator::Nop
                | Operator::I32Const { .. }
                | Operator::I64Const { .. }
                | Operator::F32Const { .. }
                | Operator::F64Const { .. }
                | Operator::If { .. }
                | Operator::BrIf { .. }
                | Operator::BrTable { .. }
                | Operator::Select
                | Operator::TypedSelect { .. }
        ) || matches!(
            operator,
            Operator::GlobalGet { global_index } | Operator::GlobalSet { global_index }
                if self.global_register(*global_index).is_some()
        ) || (numeric_operator(operator).is_some() && !integer::wide_integer(operator))
            || simd::reads_aliases(operator)
            || reference::reads_aliases(operator)
            || memory::direct_access(operator).is_some_and(|(_, memarg)| {
                matches!(
                    self.memory_registers.get(memarg.memory as usize),
                    Some(Some(_))
                )
            })
    }

    /// Materialize positions that alias `local` before the local is overwritten.
    #[inline]
    pub(super) fn materialize_local_aliases(&mut self, local: Register) -> Result<(), Diagnostic> {
        for position in 0..usize::from(self.depth).min(self.aliases.len()) {
            if self.aliases[position] == Some(Alias::Local(local)) {
                self.aliases[position] = None;
                let position = Register::from_raw(position as u16);
                self.emit_emission(wasm_emit::move_register(position, local))?;
            }
        }
        Ok(())
    }

    #[inline]
    pub(super) fn push_alias(&mut self, alias: Alias) -> Result<(), Diagnostic> {
        let position = self.push()?.index();
        if self.aliases.len() <= position {
            self.aliases.resize(position + 1, None);
        }
        self.aliases[position] = Some(alias);
        Ok(())
    }

    /// Record that the last emitted instruction wrote the operand-stack top.
    #[inline]
    pub(super) fn produced(&mut self, result: Register) {
        self.producer = Some((self.code.len() - 1, result));
    }

    /// The previous operator's last instruction, when it alone wrote `value`
    /// and nothing has been emitted since: it may be rewritten in place.
    #[inline]
    pub(super) fn previous_producer(&self, value: Register) -> Option<usize> {
        self.previous
            .filter(|(pc, result)| *result == value && pc + 1 == self.code.len())
            .map(|(pc, _)| pc)
    }

    #[inline]
    pub(super) fn instruction(&self, pc: usize) -> WideInstruction {
        crate::bytecode::widen(self.code[pc], &self.wide)
    }

    /// Write `value` into `local`: redirect its producer when it was the
    /// immediately preceding instruction, otherwise copy it.
    pub(super) fn store_register_local(&mut self, local: Register) -> Result<(), Diagnostic> {
        if let Some(value) = self.top_i32_constant() {
            let position = self.pop_position()?;
            self.take_alias(position);
            self.materialize_local_aliases(local)?;
            return self.load_i32(local, value);
        }
        if let Some(value) = self.top_i64_constant() {
            let position = self.pop_position()?;
            self.take_alias(position);
            self.materialize_local_aliases(local)?;
            return self.load_scalar(local, WasmValue::I64(i64::from(value)));
        }
        let value = self.pop()?;
        let emitted = self.code.len();
        self.materialize_local_aliases(local)?;
        if value == local {
            return Ok(());
        }
        if self.code.len() == emitted
            && let Some(pc) = self.previous_producer(value)
        {
            let mut instruction = self.instruction(pc);
            instruction.set_result_register(local);
            self.code.pop();
            return self.emit(
                instruction.op(),
                Register::from_raw(instruction.a()),
                Register::from_raw(instruction.b()),
                Register::from_raw(instruction.c()),
                instruction.imm(),
            );
        }
        self.emit_emission(wasm_emit::move_register(local, value))
    }

    /// An i32 operator in its first-class form; a constant right operand
    /// becomes the immediate.
    /// The last emitted instruction, when no label lies at or after it and
    /// the next instruction may therefore replace it.
    #[inline]
    pub(super) fn fusable_last(&self) -> Option<(usize, crate::bytecode::WideInstruction)> {
        let pc = self.code.len().checked_sub(1)?;
        (pc >= self.fusion_floor).then(|| (pc, self.instruction(pc)))
    }

    /// Whether `register` holds a Wasm local rather than an operand-stack value.
    #[inline]
    pub(super) fn is_local_register(&self, register: Register) -> bool {
        self.local_base
            .is_some_and(|base| (base..base.offset(self.locals)).contains(&register))
    }

    /// The shift of `(x >>> k) & m` when it was emitted last and its result
    /// is the stack value the mask consumes: its source and amount.
    pub(super) fn take_bit_field_shift(&mut self, shifted: Register) -> Option<(Register, u16)> {
        let (_, shift) = self.fusable_last()?;
        if !wasm_emit::is_immediate_of(shift, I32BinaryOperator::ShiftRightUnsigned)
            || shift.register_a() != shifted
            || self.is_local_register(shifted)
        {
            return None;
        }
        // Wasm takes shift amounts modulo the width; others keep two operators.
        let amount = u16::try_from(shift.imm())
            .ok()
            .filter(|amount| u32::from(*amount) < i32::BITS)?;
        self.code.pop();
        Some((shift.register_b(), amount))
    }

    pub(super) fn i32_binary(&mut self, operator: I32BinaryOperator) -> Result<(), Diagnostic> {
        let constant = self.top_i32_constant();
        let right = match constant {
            Some(_) => {
                let position = self.pop_position()?;
                self.take_alias(position);
                Register::from_raw(0)
            }
            None => self.pop()?,
        };
        let left = self.pop()?;
        let result = self.push()?;
        let emission = match constant {
            Some(value) => {
                // A logical shift under a constant mask fuses into one bit-field extract.
                let bit_field = (operator == I32BinaryOperator::And)
                    .then(|| self.take_bit_field_shift(left))
                    .flatten();
                match bit_field {
                    Some((source, amount)) => {
                        wasm_emit::bit_field_extract(
                            result,
                            source,
                            Register::from_raw(amount),
                            value as u32,
                        )
                    }
                    None => wasm_emit::i32_binary_immediate(operator, result, left, value as u32),
                }
            }
            None => wasm_emit::i32_binary(operator, result, left, right),
        };
        self.emit_emission(emission)?;
        self.produced(result);
        Ok(())
    }

    /// Load a defaultable local type's default value.
    #[inline]
    pub(super) fn load_default(
        &mut self,
        result: Register,
        ty: wasmparser::ValType,
    ) -> Result<(), Diagnostic> {
        let constant = self.default_constant(ty)?;
        self.emit_emission(wasm_emit::load_constant(result, constant))
    }

    pub(super) fn default_constant(&mut self, ty: wasmparser::ValType) -> Result<u32, Diagnostic> {
        let constant = match ty {
            wasmparser::ValType::Ref(_) => Constant::Null,
            wasmparser::ValType::I32 | wasmparser::ValType::F32 => return Ok(ZERO_LOCAL_CONSTANT),
            ty => WasmType::from_wasm(ty)
                .and_then(|ty| ty.default_value())
                .and_then(|value| value.constant())
                .ok_or_else(|| Diagnostic::unsupported(self.name, "non-defaultable Wasm local"))?,
        };
        self.append_constant(constant)
    }
}
