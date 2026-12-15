//! Function compiler core: register allocation.

use super::*;

impl<'a, 'b> FunctionCompiler<'a, 'b> {
    /// The function-wide register holding `undefined`, the receiver of plain calls.
    pub(in crate::compile) fn undefined_register(&mut self) -> Register {
        self.regs.shared_undefined.used = true;
        self.regs.shared_undefined.register
    }

    /// The `undefined` register frame entry must set, if any call uses it.
    pub(in crate::compile) fn used_undefined_register(&self) -> Option<Register> {
        self.regs
            .shared_undefined
            .used
            .then_some(self.regs.shared_undefined.register)
    }

    pub(in crate::compile) fn reg(&mut self) -> Register {
        let value = self.regs.next_reg;
        if value.raw() >= SET_THIS_REGISTER {
            self.reject_packed_domain("register allocation exceeds its encoded domain");
            return Register::from_raw(0);
        }
        self.regs.next_reg = value.offset(1);
        self.regs.max_reg = self.regs.max_reg.max(self.regs.next_reg);
        value
    }

    pub(in crate::compile) fn local_register(&self, atom: Atom) -> Option<Register> {
        let slot = self.regs.local_slots.get(&atom)?;
        self.regs
            .local_registers
            .get(usize::from(*slot))
            .copied()
            .flatten()
    }

    /// Whether `atom` is a promoted local some expression writes (`clobbered_locals`).
    pub(in crate::compile) fn local_is_clobbered(&self, atom: Atom) -> bool {
        self.regs
            .local_slots
            .get(&atom)
            .is_some_and(|slot| self.regs.clobbered_locals.contains(usize::from(*slot)))
    }

    /// Whether `register` holds a promoted local: promoted locals occupy the registers
    /// below the shared `undefined` register.
    pub(in crate::compile) fn is_promoted_register(&self, register: Register) -> bool {
        register < self.regs.shared_undefined.register
    }

    /// Compiles `expression` as the last operand its consumer evaluates before executing.
    pub(in crate::compile) fn last_operand(&mut self, expression: &Expression<'_>) -> Register {
        self.last_operand = true;
        let result = self.expression(expression);
        self.last_operand = false;
        result
    }

    pub(in crate::compile) fn promoted_local_layout(&self) -> Vec<crate::bytecode::LocalRegister> {
        self.regs
            .local_registers
            .iter()
            .enumerate()
            .filter_map(|(local, register)| {
                Some(crate::bytecode::LocalRegister {
                    local: u16::try_from(local).ok()?,
                    register: (*register)?,
                })
            })
            .collect()
    }

    pub(in crate::compile) fn release_temporaries(&mut self) {
        self.regs.next_reg = self
            .statement_completion
            .register()
            .map_or(self.regs.temporary_floor, |register| {
                self.regs.temporary_floor.max(register.offset(1))
            });
    }

    /// Compiles `body` with the temporaries allocated past `result` free again: the caller
    /// proves that only `result` and the registers below it are live where `body` starts.
    pub(in crate::compile) fn reuse_temporaries_from<T>(
        &mut self,
        result: Register,
        body: impl FnOnce(&mut Self) -> T,
    ) -> T {
        debug_assert!(result >= self.regs.temporary_floor && result < self.regs.next_reg);
        self.regs.next_reg = result.offset(1);
        body(self)
    }

    /// Compiles `body` with every register allocated so far kept from statement-level
    /// release, for a construct that reads them after the body's statements run.
    pub(in crate::compile) fn with_registers_held<T>(
        &mut self,
        body: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let floor = std::mem::replace(&mut self.regs.temporary_floor, self.regs.next_reg);
        let result = body(self);
        self.regs.temporary_floor = floor;
        result
    }
}
