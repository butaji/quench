//! The code of dynamic words (`dynamic`): a value boxed where its kind joins into one, and a word's tag read where a
//! use needs one kind, by the rows of `staged::residual_word`.
use super::emit::{Emitter, Held};
use super::kinds::{Val, RANK_NUMBER};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::WideInstruction;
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

    /// Whether two values, a dynamic word and a value of a single word (`dynamic::word_identity`), are one.
    pub(super) fn word_identical(
        &mut self,
        (left, left_kind): (Held, &Val),
        (right, right_kind): (Held, &Val),
    ) -> Result<ir::Value, String> {
        let left = self.boxed(left, left_kind)?;
        let right = self.boxed(right, right_kind)?;
        Ok(word::same(code::scalar_machine(self.b), left, right))
    }

    /// Whether `held`, of a kind that may hold an object (`instance::Instance::Object`), addresses one.
    pub(super) fn addresses(&mut self, held: Held, kind: &Val) -> Result<ir::Value, String> {
        let Held::Pointer(address) = held else {
            return Err(format!("{kind:?} held as no word"));
        };
        Ok(word::is_tagged(
            code::scalar_machine(self.b),
            address,
            word::OBJECT_TAG,
        ))
    }

    /// Checks the dynamic word a use of one kind reads (`dynamic::assumed`), the run restarting as the engine's where
    /// it holds another (which raises a null base's TypeError itself), and holds it as that kind from there on.
    pub(super) fn assume(
        &mut self,
        state: &mut [Val],
        instruction: WideInstruction,
    ) -> Result<(), String> {
        let Some((register, kind)) = super::dynamic::assumed(&self.context(), instruction, state)
        else {
            return Ok(());
        };
        let Held::Pointer(boxed) = self.read(register, &state[register]) else {
            return Err("a dynamic word held as no word".into());
        };
        let machine = code::scalar_machine(self.b);
        let (holds, held) = match kind {
            Val::Number => {
                let number = word::unboxed_number(machine, boxed);
                (
                    word::is_number(machine, boxed),
                    Held::Number(number, RANK_NUMBER),
                )
            }
            Val::Str => {
                let string = machine.raw_binary_imm(Binary::Sub, boxed, word::STRING_TAG);
                (
                    word::is_tagged(machine, boxed, word::STRING_TAG),
                    Held::Pointer(string),
                )
            }
            _ => (
                word::is_tagged(machine, boxed, word::OBJECT_TAG),
                Held::Pointer(boxed),
            ),
        };
        self.restart_unless(|b, on, restart| code::branch(b, holds, on, restart));
        self.write(register, &kind, held);
        state[register] = kind;
        Ok(())
    }
}
