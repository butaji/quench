//! The control a residual row ends in, and the row's run over the registers' homes: a conditional is fused into the
//! value it tests, and a call or a return realizes its result (`Emitter::step`).
use super::super::emit::{Emitter, Held};
use super::super::kinds::{self, Val};
use super::super::lower::Key;
use super::super::ops;
use super::homes::Registers;
use super::{binary_operator_of, loosely, successors};
use quench_layers::engine::closed::{self, ClosedPlans, Flow, Rep, Stepped};
use quench_layers::engine::closed_code::ir;
use quench_runtime::bytecode::{Constant, Register, WideInstruction};
use quench_runtime::staged::{DecodeContext, meaning, meaning_facts};

/// What a row reads of its operands beyond their kinds: the loose reading of `undefined`, the null and text relations,
/// and the homes a store or a call reads from.
struct RowFacts<'a> {
    loose: bool,
    null_zero: bool,
    text_numbers: bool,
    undefined_nan: bool,
    record: Option<(usize, ir::Value)>,
    converted: Option<(usize, ir::Value, Rep)>,
    after: &'a [Val],
}

/// The staged constant a row reads at a constant operand: a loose equality reads `undefined` as `null`.
fn row_constant(
    constant: Option<&Constant>,
    loose: bool,
) -> Option<quench_runtime::staged::Constant> {
    let value = match constant? {
        Constant::Number(number) => quench_runtime::Value::number(*number),
        Constant::Null => quench_runtime::Value::NULL,
        // A loose equality reads `undefined` as `null`; a strict one by its own word (`UNDEFINED_WORD`).
        Constant::Undefined if loose => quench_runtime::Value::NULL,
        Constant::Undefined => quench_runtime::Value::UNDEFINED,
        _ => return None,
    };
    Some(quench_runtime::staged::Constant::untyped(value))
}

/// Whether `plans` stores a capture into a slot every store fills with a whole value (`SlotAt::Known`,
/// `heap_emit::slot_plan`): its reads fold to that value, so the store writes nothing at run time.
fn captures_whole(plans: &ClosedPlans, instruction: WideInstruction) -> bool {
    matches!(plans.slot, Some(closed::SlotAt::Known))
        && instruction
            .op()
            .traits()
            .has(quench_runtime::bytecode::Traits::CAPTURE_STORE)
}

impl Emitter<'_, '_> {
    /// Runs the instruction at `pc` by its staged row over the registers (`closed::step`) and goes where
    /// it ends: `false` where no closed row is the instruction's (the caller lowers it).
    pub(in crate::aot::residual) fn step(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        returning: bool,
    ) -> Result<bool, String> {
        // The arguments rows are the emitter's own (`Emitter::value`): the closed frame keeps no slot for them.
        if quench_runtime::staged::meaning_residual::is_arguments_length_opcode(instruction)
            || quench_runtime::staged::meaning_residual::is_argument_get_opcode(instruction)
        {
            return Ok(false);
        }
        if self.bytes_part(state, instruction)? {
            return match returning {
                true => self.returned(&self.after(pc)?, instruction.result_register()),
                false => self.value_flow(pc, instruction.defined_register()),
            }
            .map(|()| true);
        }
        let mut plans = self.plans(pc, state, instruction)?;
        plans.trap = self.trap_block();
        if captures_whole(&plans, instruction) {
            return self.jump(pc, pc + 1).map(|()| true);
        }
        let record = self.statics(state, instruction)?;
        let converted = self.converted_row(state, instruction)?;
        let after = self.after(pc)?;
        let facts = self.row_facts(state, instruction, record, converted, &after);
        let stepped = self.run_row(pc, state, instruction, plans, facts)?;
        self.field_store_word(pc, state, instruction, stepped.is_some())?;
        self.realize(pc, state, instruction, returning, &after, stepped)
    }

    /// The facts a row reads beyond the kinds of its operands (`RowFacts`).
    fn row_facts<'a>(
        &self,
        state: &[Val],
        instruction: WideInstruction,
        record: Option<(usize, ir::Value)>,
        converted: Option<(usize, ir::Value, Rep)>,
        after: &'a [Val],
    ) -> RowFacts<'a> {
        RowFacts {
            loose: loosely(instruction),
            null_zero: self.null_zero(state, instruction),
            text_numbers: binary_operator_of(instruction).is_some_and(ops::reads_text_as_number),
            undefined_nan: self.undefined_nan(state, instruction),
            record,
            converted,
            after,
        }
    }

    /// Runs the row of `instruction` at `pc` over the registers' homes (`Registers`), which yields the control it ends in.
    fn run_row(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        plans: ClosedPlans,
        facts: RowFacts<'_>,
    ) -> Result<Option<Stepped>, String> {
        let program = self.module.program;
        let loose = facts.loose;
        let constant_at = |index: usize| row_constant(program.constants.get(index), loose);
        let context = DecodeContext {
            constants: &[],
            constant_at: Some(&constant_at),
            method_sites: &[],
        };
        let this = self
            .kinds
            .this
            .is_pointer()
            .then(|| self.vars.get(self.b, Key::This));
        let mut homes = Registers {
            vars: &mut self.vars,
            before: state,
            after: facts.after,
            this,
            pointer: self.module.pointer,
            registers: self.registers,
            record: facts.record,
            converted: facts.converted,
            loose,
            null_zero: facts.null_zero,
            text_numbers: facts.text_numbers,
            undefined_nan: facts.undefined_nan,
        };
        closed::step(self.b, &mut homes, plans, instruction, context)
            .map_err(|_| self.residue_error(pc, state, instruction))
    }

    /// The error of a row that leaves residue on its operands' facts.
    fn residue_error(&self, pc: usize, state: &[Val], instruction: WideInstruction) -> String {
        let cx = self.context();
        let kind = |operand| kinds::operand(&cx, state, operand).ok();
        format!(
            "a {} row that leaves residue on its facts {:?} ({})",
            quench_runtime::bytecode::Op::NAMES[instruction.op() as usize],
            [kind(instruction.operand_b()), kind(instruction.operand_c())],
            self.site(pc)
        )
    }

    /// Writes the pointer a field store wrote (`field_cache`) to the variable the reads after it take.
    fn field_store_word(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        stepped: bool,
    ) -> Result<(), String> {
        let Some(atom) = self.fields.makes(pc) else {
            return Ok(());
        };
        let slot = usize::from(instruction.register_a());
        let kind = *state.get(slot).ok_or("a store past the frame")?;
        match (stepped, self.read(slot, &kind)) {
            (true, Held::Pointer(word)) => {
                let var = self.vars.get(self.b, Key::Field(atom));
                self.b.def_var(var, word);
                Ok(())
            }
            _ => Err(format!(
                "a field store of function {} pc {pc} with no pointer word",
                self.index
            )),
        }
    }

    /// Realizes the control a row ended in at `pc`: `false` where no closed row ran.
    fn realize(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        returning: bool,
        after: &[Val],
        stepped: Option<Stepped>,
    ) -> Result<bool, String> {
        match stepped {
            None => Ok(false),
            Some(Stepped::Value) if returning => self
                .returned(after, instruction.result_register())
                .map(|()| true),
            Some(Stepped::Value) => self
                .value_flow(pc, instruction.defined_register())
                .map(|()| true),
            Some(Stepped::Control(flow)) => self.flow(pc, state, instruction, flow).map(|()| true),
            Some(Stepped::Call(site)) => {
                let held = self.called(pc, state, instruction, site)?;
                if returning {
                    return self
                        .ret(held, &after[usize::from(site.result)])
                        .map(|()| true);
                }
                let result = usize::from(site.result);
                self.write(result, &after[result], held);
                self.jump(pc, pc + 1).map(|()| true)
            }
        }
    }

    /// Whether `instruction` relates a `null` operand to a Number, which reads `null` as the int32 zero (`ops::null_relation`).
    pub(super) fn null_zero(&self, state: &[Val], instruction: WideInstruction) -> bool {
        let Some(operator) = binary_operator_of(instruction) else {
            return false;
        };
        let cx = self.context();
        let (Ok(left), Ok(right)) = (
            kinds::operand(&cx, state, instruction.operand_b()),
            kinds::operand(&cx, state, instruction.operand_c()),
        ) else {
            return false;
        };
        ops::null_relation(operator, &left, &right)
    }

    /// Whether `instruction` reads an `undefined` operand as its Number, NaN: its kinds' numeric pair
    /// (`ops::numeric_pair`) reads that operand as a Number.
    pub(super) fn undefined_nan(&self, state: &[Val], instruction: WideInstruction) -> bool {
        // A specialized numeric row (`NumericAdd`, `NumericMultiply`) is a `Binary` of its operator (`ops::arithmetic`).
        let operator = binary_operator_of(instruction)
            .or_else(|| ops::arithmetic(instruction).then(|| instruction.binary_operator()));
        let Some(operator) = operator else {
            return false;
        };
        let cx = self.context();
        let (Ok(left), Ok(right)) = (
            kinds::operand(&cx, state, instruction.operand_b()),
            kinds::operand(&cx, state, instruction.operand_c()),
        ) else {
            return false;
        };
        let (read_left, read_right) = ops::numeric_pair(&cx.facts.run, operator, &left, &right);
        [(left, read_left), (right, read_right)]
            .iter()
            .any(|(kind, read)| *kind == Val::Undefined && read.rank().is_some())
    }

    /// Realizes the control a row ended in at `pc`.
    pub(super) fn flow(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        flow: Flow,
    ) -> Result<(), String> {
        match flow {
            Flow::Jump => self.jump(pc, instruction.jump_target() as usize),
            Flow::Return(register) => self.returned(state, register),
            // What the row raises is the register's after it (a throw's operand, or the error a row defined).
            Flow::Raise(register) => {
                let after = self.after(pc)?;
                self.raise(pc, &after, register)
            }
            // The entries are the jump records after the table, the last the default.
            Flow::Table(index, entries) => {
                let blocks: Vec<_> = (0..entries).map(|_| self.b.create_block()).collect();
                closed::table(self.b, index, &blocks);
                for (entry, block) in blocks.into_iter().enumerate() {
                    self.b.switch_to_block(block);
                    self.jump(pc, pc + 1 + entry)?;
                }
                Ok(())
            }
            Flow::Branch(condition) => {
                let (on, taken) = (self.b.create_block(), self.b.create_block());
                closed::branch(self.b, condition, taken, on);
                self.b.switch_to_block(on);
                self.jump(pc, pc + 1)?;
                self.b.switch_to_block(taken);
                self.jump(pc, instruction.jump_target() as usize)
            }
        }
    }

    /// Realizes the jump after the value a row defined at `pc` into `result`. Where that jump leads to a conditional on
    /// `result`, the conditional is emitted here, in the value's own block (`fused`): its test reads the value the row
    /// produced, so a comparison branches without a boolean joined from its predecessors.
    pub(super) fn value_flow(&mut self, pc: usize, result: Option<Register>) -> Result<(), String> {
        let Some(at) = result.and_then(|result| self.fused(pc, result)) else {
            return self.jump(pc, pc + 1);
        };
        let after = self.after(pc)?;
        self.convert(&after, Some(pc), at)?;
        self.at = at;
        self.vars.at = at;
        let state = self.state(at)?;
        let branch = self.code[at];
        match self.decided(at, branch) {
            Some(only) => self.jump(at, only)?,
            None if self.step(at, &state, branch, false)? => {}
            None => {
                return Err(format!(
                    "a conditional at {at} of function {} that no row runs",
                    self.index
                ));
            }
        }
        if meaning::is_jump(self.code[pc + 1]) && self.blocks[pc + 1].is_none() {
            self.skipped = Some(pc + 1);
        }
        Ok(())
    }

    /// The conditional that runs next after `pc` (at its successor, or at a jump's target), when it tests `result` and
    /// no handler protects it.
    pub(super) fn fused(&self, pc: usize, result: Register) -> Option<usize> {
        let next = *self.code.get(pc + 1)?;
        let at = if let Some(target) = meaning_facts::jump_destination(next) {
            target
        } else if self.enters_elsewhere(pc + 1, pc) {
            // A fallthrough is fused only into a join another reachable edge enters: the join keeps that edge, so its
            // phi pass has a predecessor (`remove_constant_phis` rejects a join that loses its only one).
            pc + 1
        } else {
            return None;
        };
        let branch = *self.code.get(at)?;
        let conditional = meaning_facts::jump_tested_register(meaning::performed(branch).as_ref())
            == Some(result);
        (conditional && self.handler(at).is_none() && !self.is_copy_head(at)).then_some(at)
    }

    /// Whether a reached instruction other than `from` jumps to `to`, so `to` keeps a predecessor when `from` falls
    /// through to it.
    pub(super) fn enters_elsewhere(&self, to: usize, from: usize) -> bool {
        let from_enters =
            self.kinds.states.reached(from) && successors(from, self.code[from]).contains(&to);
        self.entries[to] > u32::from(from_enters)
    }

    /// Returns what `register` holds in the kinds `state`.
    pub(super) fn returned(&mut self, state: &[Val], register: Register) -> Result<(), String> {
        let kind = kinds::register(state, register)?;
        let held = self.read(usize::from(register), &kind);
        self.ret(held, &kind)
    }
}
