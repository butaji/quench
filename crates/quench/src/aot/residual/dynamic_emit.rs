//! The code of dynamic words (`dynamic`): a value boxed where its kind joins into one, and a word's tag read where a
//! use needs one kind, by the rows of `staged::residual_word`.
use super::emit::{Emitter, Held};
use super::kinds::{Val, RANK_NUMBER};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{typeof_test, ImmediateRole, WideInstruction};
use quench_runtime::staged::machine::{Binary, MachineScalar};
use quench_runtime::staged::residual_word as word;

impl Emitter<'_, '_> {
    /// `held`, a value of the boxable kind `have` (`dynamic::boxable`), as a dynamic word holds it.
    pub(super) fn boxed(&mut self, held: Held, have: &Val) -> Result<ir::Value, String> {
        let pointer = self.module.pointer;
        Ok(match (have, held) {
            (Val::Dynamic(_), Held::Pointer(boxed)) => boxed,
            (Val::Null, _) => code::constant(self.b, pointer, 0),
            (Val::Undefined, _) => code::constant(self.b, pointer, code::UNDEFINED_WORD),
            (Val::Bool(value), _) => {
                code::constant(self.b, pointer, word::FALSE_WORD + i64::from(*value))
            }
            (Val::Boolean, Held::Boolean(byte)) => {
                word::boxed_boolean(code::scalar_machine(self.b), byte)
            }
            (kind, Held::Number(value, rank)) if kind.rank().is_some() => {
                let number = self.widen(value, rank, RANK_NUMBER);
                word::boxed_number(code::scalar_machine(self.b), number)
            }
            (kind, held) if kind.string() => {
                let string = super::print::string(self, held, kind)?;
                code::offset(self.b, string, word::STRING_TAG)
            }
            (kind, Held::Pointer(address)) if !super::dynamic::classes(kind).is_empty() => address,
            (kind, _) => return Err(format!("{kind:?} boxes into no dynamic word")),
        })
    }

    /// The value in `slot`, of the boxable kind `have`, as a dynamic word holds it.
    pub(super) fn boxed_slot(&mut self, slot: usize, have: &Val) -> Result<ir::Value, String> {
        let held = self.read(slot, have);
        self.boxed(held, have)
    }

    /// `typeof x === name` (or `!==`) of a dynamic word `x` at `pc`: its tag's answer, a boolean byte, written to the
    /// result. Whether the instruction was one.
    pub(super) fn typeof_tested(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        let tested = (instruction.op().immediate_role() == ImmediateRole::UnaryOperator)
            .then(|| typeof_test(instruction.unary_operator()))
            .flatten();
        let Some((name, negated)) = tested else {
            return Ok(false);
        };
        let kind = super::kinds::register(state, instruction.register_b())?;
        if !matches!(kind, Val::Dynamic(_)) {
            return Ok(false);
        }
        let Held::Pointer(boxed) = self.read(usize::from(instruction.register_b()), &kind) else {
            return Err("a dynamic word held as no word".into());
        };
        let machine = code::scalar_machine(self.b);
        let is = word::typeof_is(machine, boxed, name, code::UNDEFINED_WORD);
        let answer = machine.raw_binary_imm(Binary::Xor, is, i64::from(negated));
        let result = usize::from(instruction.result_register());
        self.write(result, &self.after(pc)?[result], Held::Boolean(answer));
        self.jump(pc, pc + 1).map(|()| true)
    }
}
