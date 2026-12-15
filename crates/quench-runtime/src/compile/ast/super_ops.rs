use super::*;

/// The arguments of the `super` property read helper: base, key and receiver.
const SUPER_GET_ARGUMENTS: u16 = 3;
/// The arguments of the `super` property write helper: base, key, value, receiver and strictness.
const SUPER_SET_ARGUMENTS: u16 = 5;

impl FunctionCompiler<'_, '_> {
    pub(super) fn super_get(
        &mut self,
        base: Register,
        key: Register,
        receiver: Register,
    ) -> Register {
        self.emit(
            Op::RequireObjectCoercible,
            Register::from_raw(0),
            base,
            Register::from_raw(0),
            0,
        );
        let callee = self.load_name("\0quench:super-get");
        let this = self.literal(Constant::Undefined);
        let start = self.regs.next_reg;
        for argument in [base, key, receiver] {
            let slot = self.reg();
            self.emit(Op::Move, slot, argument, Register::from_raw(0), 0);
        }
        let result = self.reg();
        self.emit(
            Op::Call,
            result,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(
                start,
                SUPER_GET_ARGUMENTS,
                false,
                false,
            ),
        );
        result
    }

    pub(super) fn super_set(
        &mut self,
        base: Register,
        key: Register,
        value: Register,
        receiver: Register,
    ) {
        let callee = self.load_name("\0quench:super-set");
        let this = self.literal(Constant::Undefined);
        let strict = self.literal(Constant::Boolean(self.strict));
        let start = self.regs.next_reg;
        for argument in [base, key, value, receiver, strict] {
            let slot = self.reg();
            self.emit(Op::Move, slot, argument, Register::from_raw(0), 0);
        }
        let result = self.reg();
        self.emit(
            Op::Call,
            result,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(
                start,
                SUPER_SET_ARGUMENTS,
                false,
                false,
            ),
        );
    }

    pub(super) fn super_base(&mut self) -> Register {
        if self.supers.home {
            let receiver = self.reg();
            self.emit(
                Op::LoadThis,
                receiver,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
        }
        let home = if let Some(atom) = self.supers.home_atom {
            self.load_atom(atom)
        } else {
            self.load_name("\0quench:super")
        };
        if !self.supers.home {
            return home;
        }
        let getter = self.load_name(crate::bytecode::SUPER_BASE_BINDING);
        let this = self.literal(Constant::Undefined);
        let start = self.regs.next_reg;
        let arg = self.reg();
        self.emit(Op::Move, arg, home, Register::from_raw(0), 0);
        let result = self.reg();
        self.emit(
            Op::Call,
            result,
            getter,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(start, 1, false, false),
        );
        result
    }
}
