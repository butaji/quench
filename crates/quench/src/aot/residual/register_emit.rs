//! The registers of a residual function (`emit`) as the closed frame's homes (`engine::closed::Homes`):
//! each register lives in the variable of its kind (`lower::Key`), in the representation the kind names.
//! Moves, constants, jumps and returns are the staged rows run over these homes (`closed::step`); the
//! residual keeps only where each register lives and realizes the control a row ends in.

use super::emit::{Emitter, Held};
use super::kinds::{self, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL, Val};
use super::lower::{Key, Variables};
use super::ops;
use quench_layers::engine::closed::{self, ClosedPlans, Rep, Stepped};
use quench_layers::engine::closed_code::{self as code, frontend::FunctionBuilder, ir};
use quench_runtime::bytecode::{Traits, WideInstruction};
use quench_runtime::staged::meaning_residual;

mod control;
mod headers;
mod homes;

use headers::define_header;
use homes::Reads;

/// `undefined`'s word among objects (`Val::Nullish`, an array's hole); a loose read (`loosely`) takes it as `null`'s.
pub(super) use code::UNDEFINED_WORD;
pub(super) use headers::{grown_length_of, grown_values_of, reload_headers};

/// Whether `instruction` reads its operands loosely, where `undefined` and `null` are one: a truthiness test, or a
/// loose equality.
fn loosely(instruction: WideInstruction) -> bool {
    use oxc_ast::ast::BinaryOperator as B;
    use quench_runtime::bytecode::Traits;
    instruction.op().traits().has(Traits::TRUTHINESS_JUMP)
        || binary_operator_of(instruction).is_some_and(|operator| {
            operator == B::Equality as u32 || operator == B::Inequality as u32
        })
}

/// The binary operator `instruction` applies to its two operands (`operand_b`, `operand_c`), if it has one.
fn binary_operator_of(instruction: WideInstruction) -> Option<u32> {
    use quench_runtime::bytecode::{FieldLayout, ImmediateRole, InstructionField};
    let op = instruction.op();
    if op.field_layout(InstructionField::A) == FieldLayout::BinaryOperator {
        Some(instruction.binary_operator_field())
    } else if op.immediate_role() == ImmediateRole::BinaryOperator {
        Some(instruction.binary_operator())
    } else {
        None
    }
}

/// The value of a register a fast copy reads at its stepped value (`loop_step::StepRead`): the counter's int32 plus the
/// register's offset from it at this read. An int kind only, so the value is the register's int32 whole.
fn stepped_read(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    kind: &Val,
) -> Option<Held> {
    if !matches!(kind, Val::Int(_)) {
        return None;
    }
    let step = *vars
        .steps
        .iter()
        .find(|step| usize::from(step.slot) == slot)?;
    Some(Held::Number(
        counter_offset(b, vars, step.counter, step.rel, step.adjust),
        RANK_INT32,
    ))
}

/// The int32 `counter` (read here) plus `rel` (an int64) plus `adjust`: the value of a stepped register (`loop_step`),
/// which is int32 by its fact.
pub(super) fn counter_offset(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    counter: u16,
    rel: ir::Value,
    adjust: i64,
) -> ir::Value {
    let var = vars.get(b, Key::Numeric(usize::from(counter), RANK_INT32));
    let counter = b.use_var(var);
    let wide = code::sign_extended(b, counter);
    let value = code::sum(b, wide, rel);
    let value = code::offset(b, value, adjust);
    code::truncated(b, value)
}

/// `held`'s word and the representation it is in.
pub(super) fn rep_of(held: Held) -> (Option<ir::Value>, Rep) {
    match held {
        Held::Number(value, RANK_INT32) => (Some(value), Rep::Int32),
        Held::Number(value, RANK_OPTIONAL) => (Some(value), Rep::Optional),
        Held::Number(value, _) => (Some(value), Rep::Float64),
        Held::Pointer(value) => (Some(value), Rep::Word),
        Held::Boolean(value) => (Some(value), Rep::Byte),
        Held::Known | Held::Bytes(..) => (None, Rep::Static),
    }
}

/// The value `value` of representation `rep` as the residual holds it.
pub(super) fn held_of(value: ir::Value, rep: Rep) -> Held {
    match rep {
        Rep::Int32 => Held::Number(value, RANK_INT32),
        Rep::Float64 => Held::Number(value, RANK_NUMBER),
        Rep::Optional => Held::Number(value, RANK_OPTIONAL),
        Rep::Word => Held::Pointer(value),
        Rep::Byte => Held::Boolean(value),
        Rep::Static => Held::Known,
    }
}

/// `value` of rank `from` as rank `to`: wider, or narrower where a fact proved the narrower kind holds it (a relation
/// held of an int32 or `undefined`, which an absent value fails). An int32 widens to an int32-or-absent word by
/// sign extension, that word to a Number by its int32 or NaN (`closed_code::optional_number`); an absent word's low
/// half, and a NaN's saturated int32, is 0.
pub(super) fn widen(b: &mut FunctionBuilder<'_>, value: ir::Value, from: u8, to: u8) -> ir::Value {
    match (from, to) {
        (from, to) if from == to => value,
        (RANK_INT32, RANK_OPTIONAL) => code::sign_extended(b, value),
        (RANK_OPTIONAL, RANK_INT32) => code::truncated(b, value),
        (RANK_OPTIONAL, _) => code::optional_as_number(b, value),
        (_, RANK_OPTIONAL) => code::optional_of_number(b, value),
        (RANK_INT32, _) => code::widen(b, value),
        _ => code::narrow(b, value),
    }
}

/// The value register or local `slot` of kind `kind` holds.
pub(super) fn read_slot(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    kind: &Val,
) -> Held {
    if let Some(held) = stepped_read(b, vars, slot, kind) {
        return held;
    }
    let mut use_key = |key| {
        let var = vars.get(b, key);
        b.use_var(var)
    };
    match kind {
        kind if kind.held_pair() => {
            Held::Bytes(use_key(Key::Bytes(slot)), use_key(Key::Length(slot)))
        }
        kind if kind.is_pointer() => Held::Pointer(use_key(Key::Pointer(slot))),
        Val::Boolean => Held::Boolean(use_key(Key::Boolean(slot))),
        kind => kind.held_rank().map_or(Held::Known, |rank| {
            Held::Number(use_key(Key::Numeric(slot, rank)), rank)
        }),
    }
}

/// Defines register or local `slot` of kind `kind` as `held`, widened to the kind's rank. A growing array's header is
/// defined with its pointer (`define_header`).
pub(super) fn write_slot(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    kind: &Val,
    held: Held,
) {
    // A stepped register's value is its counter's form at each read (`stepped_read`), and at each exit (`exit_steps`).
    if vars.steps.iter().any(|step| usize::from(step.slot) == slot) {
        return;
    }
    match (kind, held) {
        (kind, Held::Bytes(bytes, length)) if kind.held_pair() => {
            def(b, vars, Key::Bytes(slot), bytes);
            def(b, vars, Key::Length(slot), length);
        }
        (kind, Held::Number(value, from)) => {
            if let Some(rank) = kind.held_rank() {
                let value = widen(b, value, from, rank);
                def(b, vars, Key::Numeric(slot, rank), value);
            }
        }
        // An int32-or-absent field's or element's load is its word (`object_emit::place`).
        (kind, Held::Pointer(value)) if kind.held_rank() == Some(RANK_OPTIONAL) => {
            def(b, vars, Key::Numeric(slot, RANK_OPTIONAL), value);
        }
        (kind, Held::Pointer(value)) if kind.is_pointer() => {
            def(b, vars, Key::Pointer(slot), value);
            if vars.header(kind) && vars.holds_headers() {
                define_header(b, vars, slot, value);
            }
        }
        (Val::Boolean, Held::Boolean(value)) => def(b, vars, Key::Boolean(slot), value),
        _ => {}
    }
}

fn def(b: &mut FunctionBuilder<'_>, vars: &mut Variables, key: Key, value: ir::Value) {
    let var = vars.get(b, key);
    b.def_var(var, value)
}

impl Emitter<'_, '_> {
    /// Runs the instruction at `pc` by its staged row over the registers (`closed::step`) and goes where
    /// it ends: `false` where no closed row is the instruction's (the caller lowers it).
    pub(super) fn step(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        returning: bool,
    ) -> Result<bool, String> {
        // The arguments rows are the emitter's own (`Emitter::value`): the closed frame keeps no slot for them.
        if is_argument_row(instruction) {
            return Ok(false);
        }
        if self.bytes_part(state, instruction)? {
            return self.bytes_row(pc, instruction, returning).map(|()| true);
        }
        let plans = self.plans(pc, state, instruction)?;
        // A capture store into a slot every store fills with a whole value (`SlotAt::Known`, `heap_emit::slot_plan`)
        // writes nothing at run time: its reads fold to that value, and the value is no word to hold.
        if stores_known_slot(&plans, instruction) {
            return self.jump(pc, pc + 1).map(|()| true);
        }
        let record = self.statics(state, instruction)?;
        let converted = self.converted_row(state, instruction)?;
        let after = self.after(pc)?;
        let reads = self.row_reads(state, instruction, record, converted);
        let stepped = self.run_row(pc, state, instruction, plans, &after, reads)?;
        if let Some(atom) = self.fields.makes(pc) {
            self.cache_field_pointer(pc, state, instruction, atom, stepped.is_some())?;
        }
        self.realize(pc, state, instruction, returning, &after, stepped)
    }

    /// What the closed row of `instruction` reads beside its operands' kinds: its closure's record and converted operand
    /// (`record`, `converted`), and the operator facts its reads take (`loosely`, `null_zero`, `text_numbers`).
    fn row_reads(
        &self,
        state: &[Val],
        instruction: WideInstruction,
        record: Option<(usize, ir::Value)>,
        converted: Option<(usize, ir::Value, Rep)>,
    ) -> Reads {
        Reads {
            record,
            converted,
            loose: loosely(instruction),
            null_zero: self.null_zero(state, instruction),
            text_numbers: binary_operator_of(instruction).is_some_and(ops::reads_text_as_number),
        }
    }

    /// Realizes a string chain's part at `pc` (`bytes_part`): its bytes are the value, which goes where the row's would.
    fn bytes_row(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        returning: bool,
    ) -> Result<(), String> {
        match returning {
            true => self.returned(&self.after(pc)?, instruction.result_register()),
            false => self.value_flow(pc, instruction.defined_register()),
        }
    }

    /// Caches the pointer a field store of `atom` at `pc` made in the variable the reads after it take (`field_cache`):
    /// the stored register's word, which the row must have stepped to.
    fn cache_field_pointer(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        atom: u32,
        stepped: bool,
    ) -> Result<(), String> {
        let slot = usize::from(instruction.register_a());
        let kind = state.get(slot).ok_or("a store past the frame")?.clone();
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

    /// Realizes what the row `stepped` to at `pc` (`Stepped`): its value, control or call, where none ran `false`.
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
    fn null_zero(&self, state: &[Val], instruction: WideInstruction) -> bool {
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
}

/// Whether `instruction` is a capture store into a slot every store fills with a whole value (`SlotAt::Known`,
/// `heap_emit::slot_plan`): it writes nothing at run time, and its reads fold to that value.
fn stores_known_slot(plans: &ClosedPlans, instruction: WideInstruction) -> bool {
    matches!(plans.slot, Some(closed::SlotAt::Known))
        && instruction.op().traits().has(Traits::CAPTURE_STORE)
}

/// Whether `instruction` is an arguments row: its `arguments` length or element, which the emitter runs (`Emitter::value`).
fn is_argument_row(instruction: WideInstruction) -> bool {
    meaning_residual::is_arguments_length_opcode(instruction)
        || meaning_residual::is_argument_get_opcode(instruction)
}
