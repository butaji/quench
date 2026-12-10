//! Values in registers: reads and writes of a slot's word, operands, the kinds a value instruction defines, and the widening of numbers.
use super::super::kinds::{Argc, RANK_INT32, RANK_NUMBER, Val};
use super::super::{kinds, ops};
use super::{Emitter, Held};
use quench_layers::engine::closed_code::ir::types;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Operand, OperandKind, WideInstruction};
use quench_runtime::staged::{Operation, meaning, meaning_residual};

impl<'a, 'f> Emitter<'a, 'f> {
    /// `value` of rank `from` as rank `to` (never narrower).
    pub(in crate::aot::residual) fn widen(
        &mut self,
        value: ir::Value,
        from: u8,
        to: u8,
    ) -> ir::Value {
        super::super::register_emit::widen(self.b, value, from, to)
    }

    /// Notes a call the emitter makes at the instruction being emitted: the field table must kill at it.
    pub(in crate::aot::residual) fn note_call(&mut self) {
        // An allocation (a closure, an array, an object literal) runs no guest code and writes only what it makes.
        let allocates =
            quench_runtime::staged::Allocation::decode(self.code[self.at], &[]).is_some();
        if !allocates && !self.fields.kills_at(self.at) {
            self.call_unkilled = true;
        }
    }

    /// Reloads the headers of the growing arrays the instruction at `self.at` finds in registers, after a call that may
    /// have grown them (`register_emit::reload_headers`).
    pub(in crate::aot::residual) fn reload_headers(&mut self) {
        self.reload_headers_at(self.at);
    }

    /// Continues at `block`, the leader of the instruction at `pc`. A handler's block is entered only by a throwing
    /// call, which may have grown the arrays a register holds, so it reloads their headers (`reload_headers_at`).
    pub(in crate::aot::residual) fn enter_block(&mut self, block: ir::Block, pc: usize) {
        self.b.switch_to_block(block);
        let handler = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index))
            .handlers
            .iter()
            .any(|handler| handler.target as usize == pc);
        if handler {
            self.reload_headers_at(pc);
        }
    }

    /// `reload_headers` for the instruction at `pc`: a handler's block reloads where its throwing calls may have grown.
    pub(in crate::aot::residual) fn reload_headers_at(&mut self, pc: usize) {
        if self.vars.looped(pc) {
            self.load_headers(pc);
        }
    }

    /// Defines the header variables of the growing arrays the instruction at `pc` finds in registers.
    pub(super) fn load_headers(&mut self, pc: usize) {
        let kinds = self.kinds;
        if let Some(state) = kinds.states.get(pc) {
            super::super::register_emit::reload_headers(self.b, &mut self.vars, &state);
        }
    }

    /// The length word of the growing array in frame slot `slot`, from its header.
    pub(in crate::aot::residual) fn grown_length(&mut self, slot: usize) -> ir::Value {
        super::super::register_emit::grown_length_of(self.b, &mut self.vars, slot)
    }

    /// The values pointer of the growing array in frame slot `slot`, from its header.
    pub(in crate::aot::residual) fn grown_values(&mut self, slot: usize) -> ir::Value {
        super::super::register_emit::grown_values_of(self.b, &mut self.vars, slot)
    }

    pub(in crate::aot::residual) fn read(&mut self, slot: usize, kind: &Val) -> Held {
        super::super::register_emit::read_slot(self.b, &mut self.vars, slot, kind)
    }

    pub(in crate::aot::residual) fn write(&mut self, slot: usize, kind: &Val, held: Held) {
        super::super::register_emit::write_slot(self.b, &mut self.vars, slot, kind, held)
    }

    /// An operand's code and kind: a register's variable, or a constant.
    pub(in crate::aot::residual) fn operand(
        &mut self,
        state: &[Val],
        operand: Operand,
    ) -> Result<(Held, Val), String> {
        let cx = self.context();
        let kind = kinds::operand(&cx, state, operand)?;
        if operand.kind() == Some(OperandKind::Register) {
            let register = usize::from(
                operand
                    .register_index()
                    .ok_or("a register operand without its register")?,
            );
            return Ok((self.read(register, &kind), kind));
        }
        let number = ops::constant_number(&cx, operand);
        Ok((
            match (&kind, number) {
                (kind, Some(number)) if kind.held_rank() == Some(RANK_INT32) => Held::Number(
                    code::constant(self.b, types::I32, i64::from(number as i32)),
                    RANK_INT32,
                ),
                (Val::Number | Val::Real(..), Some(number)) => {
                    Held::Number(code::number(self.b, number), RANK_NUMBER)
                }
                (Val::Null, _) => self.null(),
                _ => Held::Known,
            },
            kind,
        ))
    }

    /// Whether `instruction` is a binary row (a Number row or a comparison's jump) an operand of which no value
    /// reaches (`Val::Unset`): the solve proved it never runs, as `ret` holds a return of no value, so it is the
    /// restart's (`trap`), never a decline.
    pub(super) fn unreached(&self, state: &[Val], instruction: WideInstruction) -> bool {
        let cx = self.context();
        let unset = |operand| matches!(kinds::operand(&cx, state, operand), Ok(Val::Unset));
        (Operation::<u64, ()>::number_of(instruction).is_some()
            || meaning::is_jump_binary_false(instruction))
            && (unset(instruction.operand_b()) || unset(instruction.operand_c()))
    }

    /// The value a non-call instruction defines.
    pub(super) fn value(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Held, String> {
        Ok(match instruction.op() {
            // A Number row its kinds did not plan (an update of a non-number) has no hand form.
            _ if Operation::<u64, ()>::number_of(instruction).is_some() => {
                let cx = self.context();
                let kind = |operand| kinds::operand(&cx, state, operand).ok();
                return Err(format!(
                    "a Number row of no numbers ({} of {:?})",
                    quench_runtime::bytecode::Op::NAMES[instruction.op() as usize],
                    [kind(instruction.operand_b()), kind(instruction.operand_c())]
                ));
            }
            _ if meaning_residual::is_arguments_length_opcode(instruction) => {
                let Argc::Count(count) = self.kinds.argc else {
                    return Err("an arguments length of a function no single count reaches".into());
                };
                Held::Number(code::constant(self.b, types::I32, count as i64), RANK_INT32)
            }
            _ if meaning_residual::is_argument_get_opcode(instruction) => {
                self.argument_get(state, instruction)?
            }
            _ => Held::Known,
        })
    }
}
