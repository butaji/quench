//! An element key that is another register plus a constant (`x[p - 1]`, `x[p + row]` of a constant row): the read is
//! at the other register's element, the constant's words past it, so neighbouring reads share one scaled address and
//! each folds its offset into the load (C's `-8(%rax)`), where the key's own 32-bit sum would be widened afresh.
use super::emit::Emitter;
use super::kinds::{self, Val};
use quench_runtime::bytecode::{Operand, WideInstruction};
use quench_runtime::staged::{NumberOperation, Operation};
use quench_runtime::vm::operations::NumberArithmetic;

impl Emitter<'_, '_> {
    /// The register `key` is, plus a constant, at the read at `at`: the register and the constant, where the sum
    /// was defined in the read's block from a register the read still holds, at least 0 there, and the sum exact
    /// (no int32 wrap over the register's range).
    pub(super) fn offset_key(&self, at: usize, key: u16) -> Option<(u16, i32)> {
        let code = self.module.analysis.bodies.code(self.index);
        let def = (0..at)
            .rev()
            .take_while(|pc| !self.module.analysis.bodies.lands(self.index, pc + 1))
            .find(|pc| code[*pc].defined_register() == Some(key))?;
        let state = self.kinds.states.get(def)?.as_ref()?;
        let (source, constant) = self.sum_of(state, code[def], key)?;
        let cx = self.context();
        let kept = (def + 1..at)
            .all(|pc| !super::trails::named_writes(&cx, code[pc]).contains(&usize::from(source)));
        let range = kinds::register(state, source).ok()?.range()?;
        let exact = range.min >= 0 && range.max + i64::from(constant) <= i64::from(i32::MAX);
        let held = matches!(
            kinds::register(self.kinds.states.get(at)?.as_ref()?, source),
            Ok(Val::Int(_) | Val::Below(..))
        );
        (kept && exact && held).then_some((source, constant))
    }

    /// `instruction`, which defines `key`, as a register plus an int32 constant: the register and the constant.
    fn sum_of(&self, state: &[Val], instruction: WideInstruction, key: u16) -> Option<(u16, i32)> {
        let Some(NumberOperation::Arithmetic(
            quench_runtime::staged::numeric::ArithmeticOperation {
                destination,
                left,
                right,
                operation,
                ..
            },
        )) = Operation::<u64, ()>::number_of(instruction)
        else {
            return None;
        };
        if u16::from(destination) != key {
            return None;
        }
        // A constant, or a register the kinds hold one int32 in on every path (a binding the program never varies).
        let constant =
            |operand: Operand| match kinds::operand(&self.context(), state, operand).ok()? {
                Val::Int(range) if range.min == range.max => i32::try_from(range.min).ok(),
                _ => None,
            };
        let register =
            |operand: Operand| operand.register_index().filter(|register| *register != key);
        match operation {
            NumberArithmetic::Add => match (constant(right), constant(left)) {
                (Some(constant), _) => Some((register(left)?, constant)),
                (None, Some(constant)) => Some((register(right)?, constant)),
                _ => None,
            },
            NumberArithmetic::Subtract => Some((register(left)?, constant(right)?.checked_neg()?)),
            _ => None,
        }
    }
}
