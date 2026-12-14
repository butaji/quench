//! The Number operations of a function's rows: the int32 or binary64 row a binary operation takes on its facts, and
//! the representation an operand is read in.
use super::super::homes::{self, Registers, Reps};
use super::{Definer, int32_operation};
use quench_layers::engine::closed::{Homes, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Operand, Register, WideInstruction};

impl Definer<'_, '_, '_> {
    /// The Number operation a `Binary` is on its operands' facts: its int32 row where both operands and its result
    /// are int32s (the solve proved it, so the row's overflow and `-0` guards fold on the same facts), else the
    /// binary64 row its decode names.
    pub(super) fn number_plan(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<quench_runtime::staged::NumberOperation> {
        use quench_runtime::bytecode::ImmediateRole;
        use quench_runtime::staged::numeric::{binary_operation, int32_binary_operation};
        use quench_runtime::staged::{NumberOperation, Operation, numeric::Overflow};
        // A wrapping int32 sum (`staged::demand`) keeps the low 32 bits its readers read.
        if self.signature.wraps.wrapping.get(pc).copied().unwrap_or(false) {
            return match int32_operation(self.module, instruction) {
                Some(NumberOperation::Arithmetic(mut sum)) => {
                    sum.overflow = Overflow::Wrap;
                    Some(NumberOperation::Arithmetic(sum))
                }
                Some(NumberOperation::IncDec(mut step)) => {
                    step.overflow = Overflow::Wrap;
                    Some(NumberOperation::IncDec(step))
                }
                other => other,
            };
        }
        let int32_home = |register: Register| {
            self.signature.reps.get(usize::from(register)).and_then(Reps::one) == Some(Rep::Int32)
        };
        if let Some(Operation::Number(NumberOperation::IncDec(mut step))) =
            Operation::<(), ()>::decode(instruction, self.module.context)
        {
            // A step whose result the solve keeps in no int32 home may leave int32: it goes on as the binary64 one.
            if !int32_home(step.destination) {
                step.overflow = Overflow::Widen;
            }
            return Some(NumberOperation::IncDec(step));
        }
        if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
            return None;
        }
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        let int32 = |operand: Operand| match operand.register_index() {
            Some(register) => {
                self.signature.reps.get(usize::from(register)).and_then(Reps::one) == Some(Rep::Int32)
            }
            None => homes::constant_is_int32(self.module.program, operand),
        };
        let destination = instruction.result_register();
        let result = instruction.defined_register().is_none_or(|register| {
            self.signature.reps.get(usize::from(register)).and_then(Reps::one) == Some(Rep::Int32)
        });
        let operator = instruction.binary_operator();
        match int32(left) && int32(right) && result {
            true => int32_binary_operation(operator, destination, left, right),
            false => binary_operation(operator, destination, left, right),
        }
    }

    /// `operand`'s word in representation `rep`: an int32 widens to a binary64, a binary64 the facts prove an int32
    /// narrows.
    pub(super) fn operand(
        &mut self,
        operand: Operand,
        rep: Rep,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<ir::Value, String> {
        let mut homes = Registers {
            program: self.module.program,
            vars: &self.vars,
            reps: &self.signature.reps,
            before,
            refused: None,
            this: self.this,
            wrapped: &[],
        };
        let (value, held) = homes
            .read(self.builder, operand)
            .ok_or("an operand no word holds")?;
        match (held, rep) {
            (held, rep) if held == rep => Ok(value),
            (Rep::Int32, Rep::Float64) => Ok(code::widen(self.builder, value)),
            // `rep` is the solve's fact of what this operand passes (a return's or a parameter's join covers it):
            // a binary64 home that also holds Numbers elsewhere holds an int32 here.
            (Rep::Float64, Rep::Int32) => Ok(code::narrow(self.builder, value)),
            (held, rep) => Err(format!("a {held:?} passed as a {rep:?}")),
        }
    }
}
