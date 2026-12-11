//! The registers of a residual function (`emit`) as the closed frame's homes (`engine::closed::Homes`):
//! each register lives in the variable of its kind (`lower::Key`), in the representation the kind names.
//! Moves, constants, jumps and returns are the staged rows run over these homes (`closed::step`); the
//! residual keeps only where each register lives and realizes the control a row ends in.
use super::emit::{Emitter, Held};
use super::heap::{GROWN_LENGTH, GROWN_VALUES};
use super::kinds::{self, Val, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL};
use super::lower::{Key, Variables};
use super::ops;
use super::slots;
use quench_runtime::staged::abstract_frame::Slot;
use quench_layers::engine::closed::{self, Flow, Homes, Rep, Stepped};
use quench_layers::engine::closed_code::{
    self as code,
    frontend::{FunctionBuilder, Variable},
    ir,
};
use quench_runtime::bytecode::{Constant, Operand, Register, WideInstruction};
use quench_runtime::staged::DecodeContext;
use quench_runtime::staged::{meaning, sealed};

/// `undefined`'s word among objects (`Val::Nullish`, an array's hole); a loose read (`loosely`) takes it as `null`'s.
pub(super) use code::UNDEFINED_WORD;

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
pub(super) fn binary_operator_of(instruction: WideInstruction) -> Option<u32> {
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
        Val::Boolean | Val::StringProbe(_) => Held::Boolean(use_key(Key::Boolean(slot))),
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
        (Val::Boolean | Val::StringProbe(_), Held::Boolean(value)) => {
            def(b, vars, Key::Boolean(slot), value)
        }
        _ => {}
    }
}

fn def(b: &mut FunctionBuilder<'_>, vars: &mut Variables, key: Key, value: ir::Value) {
    let var = vars.get(b, key);
    b.def_var(var, value)
}

/// Defines the header of the growing array `record` held in frame slot `slot`: its length word and values pointer.
fn define_header(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    record: ir::Value,
) {
    let length = closed::field_read(
        b,
        record,
        sealed::Place::word(GROWN_LENGTH, sealed::Held::Int32),
    );
    let values = closed::field_read(
        b,
        record,
        sealed::Place::word(GROWN_VALUES, sealed::Held::Word),
    );
    def(b, vars, Key::GrownLength(slot), length);
    def(b, vars, Key::GrownValues(slot), values);
}

/// Reloads the header of every growing array `state` holds in a register: a call may have grown it. A register's
/// pointer is read from its variable, which holds the array on every path to the call (its kind says so).
pub(super) fn reload_headers(b: &mut FunctionBuilder<'_>, vars: &mut Variables, state: &[Val]) {
    for (slot, kind) in state.iter().enumerate() {
        if vars.header(kind) {
            let var = vars.get(b, Key::Pointer(slot));
            let record = b.use_var(var);
            define_header(b, vars, slot, record);
        }
    }
}

/// The registers as homes: read in the kinds before the step, written in the kinds after it.
struct Registers<'v> {
    vars: &'v mut Variables,
    before: &'v [Val],
    after: &'v [Val],
    /// The variable of the function's object `this`, where it has one.
    this: Option<Variable>,
    /// The machine's address type, `null`'s word (0).
    pointer: ir::Type,
    /// The function's registers: its environment locals are the frame slots past them.
    registers: usize,
    /// The home (a register, or a local past them) holding a closure whose static record a field step reads or writes, and that record's
    /// address: the closure's word for the row (`Emitter::statics`).
    record: Option<(usize, ir::Value)>,
    /// The register a store writes from into a field or closure set that holds its value in another form, and that
    /// form (`Emitter::converted_row`).
    converted: Option<(usize, ir::Value, Rep)>,
    /// Whether the step reads its operands loosely (`loosely`): `undefined`'s word reads as `null`'s.
    loose: bool,
    /// Whether the step relates a `null` operand to a Number, which reads `null` as the int32 zero (`ops::null_relation`).
    null_zero: bool,
    /// Whether the step is arithmetic that reads a text the build holds as its Number (`ops::reads_text_as_number`).
    text_numbers: bool,
}

impl Registers<'_> {
    /// The representation a register or local of kind `kind` holds its value in.
    fn fact_of(&self, kind: &Val) -> Rep {
        match kind {
            kind if kind.held_pair() => Rep::Static,
            Val::Null => Rep::Word,
            kind if kind.is_pointer() => Rep::Word,
            Val::Boolean | Val::StringProbe(_) => Rep::Byte,
            kind => match kind.held_rank() {
                Some(RANK_INT32) => Rep::Int32,
                Some(RANK_OPTIONAL) => Rep::Optional,
                Some(_) => Rep::Float64,
                None => Rep::Static,
            },
        }
    }
}

/// The word of the Number StringToNumber reads `text` as (`ops::text_number`): an int32's, else a binary64's.
fn text_number_word(builder: &mut FunctionBuilder<'_>, text: &str) -> Option<(ir::Value, Rep)> {
    let number = ops::text_number(text)?;
    Some(match super::kinds::number_kind(number) {
        Val::Int(range) => (
            code::constant(builder, ir::types::I32, range.min),
            Rep::Int32,
        ),
        _ => (code::number(builder, number), Rep::Float64),
    })
}

impl Registers<'_> {
    /// The word of a register whose kind the build knows, as the step reads it; `None` where its slot holds the word.
    /// `null`'s word is 0, `undefined`'s `UNDEFINED_WORD`, which a loose read takes as 0; a boolean the build knows is
    /// its byte where a row reads it (a store to a boolean field).
    fn known_word(
        &self,
        builder: &mut FunctionBuilder<'_>,
        kind: &Val,
    ) -> Option<Option<(ir::Value, Rep)>> {
        Some(match kind {
            Val::Null if self.null_zero => {
                Some((code::constant(builder, ir::types::I32, 0), Rep::Int32))
            }
            Val::Null => Some((code::constant(builder, self.pointer, 0), Rep::Word)),
            Val::Text(text) if self.text_numbers => text_number_word(builder, &text.get()),
            Val::Undefined => {
                let word = if self.loose { 0 } else { UNDEFINED_WORD };
                Some((code::constant(builder, self.pointer, word), Rep::Word))
            }
            Val::Bool(value) => Some((
                code::constant(builder, ir::types::I8, i64::from(*value)),
                Rep::Byte,
            )),
            _ => return None,
        })
    }
}

impl Homes for Registers<'_> {
    fn fact(&self, register: Register) -> Rep {
        self.before
            .get(usize::from(register))
            .map_or(Rep::Static, |kind| self.fact_of(kind))
    }
    fn register_count(&self) -> usize {
        self.before.len()
    }
    /// A register read as its own kind (not converted, not a record) has the slot its kind proves.
    fn slot(&self, register: Register) -> Slot {
        let index = usize::from(register);
        let substituted = self.record.is_some_and(|(at, _)| at == index)
            || self.converted.is_some_and(|(at, ..)| at == index);
        let rep = self.fact(register);
        let kind = self.before.get(index).filter(|_| !substituted);
        kind.and_then(|kind| slots::slot_of(kind, rep))
            .unwrap_or_else(|| closed::rep_slot(rep, self.proven_type(register)))
    }
    /// A non-null object's address (an instance, an error record) is a direct object's; a text or concatenation
    /// the build holds whole is a string. A union of classes is direct objects, which a nullable one reads as
    /// `null` or an object only where the row reads loosely (`read`): the word of a strict read may be `undefined`.
    fn proven_type(&self, register: Register) -> Option<quench_runtime::typed_ir::Type> {
        use quench_runtime::typed_ir::Type;
        match self.before.get(usize::from(register))? {
            Val::Object(_) | Val::Failure | Val::Union(_, false) => {
                Some(Type::DIRECT_OBJECT_FAMILY)
            }
            Val::Union(_, true) if self.loose => Some(Type::NULLABLE_DIRECT_OBJECT),
            Val::Text(_) | Val::Concat(_) | Val::Str => {
                Some(Type::language(quench_runtime::ValueType::String))
            }
            _ => None,
        }
    }
    fn read(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        operand: Operand,
    ) -> Option<(ir::Value, Rep)> {
        let slot = usize::from(operand.register_index()?);
        if let Some((_, record)) = self.record.filter(|(register, _)| *register == slot) {
            return Some((record, Rep::Word));
        }
        if let Some((_, word, rep)) = self.converted.filter(|(register, ..)| *register == slot) {
            return Some((word, rep));
        }
        let kind = self.before.get(slot)?;
        if let Some(known) = self.known_word(builder, kind) {
            return known;
        }
        let (value, rep) = rep_of(read_slot(builder, self.vars, slot, kind));
        let value = value?;
        if self.loose && kind.holds_undefined() {
            return Some((code::absent_as_null(builder, value), rep));
        }
        Some((value, rep))
    }
    fn write(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        register: Register,
        value: ir::Value,
        rep: Rep,
    ) {
        let slot = usize::from(register);
        if let Some(kind) = self.after.get(slot) {
            write_slot(builder, self.vars, slot, kind, held_of(value, rep))
        }
    }
    fn copy(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        destination: Register,
        source: Register,
    ) -> Option<ir::Value> {
        let (from, to) = (usize::from(source), usize::from(destination));
        let held = read_slot(builder, self.vars, from, self.before.get(from)?);
        write_slot(builder, self.vars, to, self.after.get(to)?, held);
        rep_of(held).0
    }
    fn this(&mut self, builder: &mut FunctionBuilder<'_>) -> Option<ir::Value> {
        Some(builder.use_var(self.this?))
    }
    /// A local is the frame slot past the registers that holds it (a frame local, or the closed function's
    /// environment scalar-replaced), read in its kind; a value the build holds whole has no word.
    fn local_load(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        slot: u16,
    ) -> Option<(ir::Value, Rep)> {
        let at = self.registers + usize::from(slot);
        if let Some((_, record)) = self.record.filter(|(home, _)| *home == at) {
            return Some((record, Rep::Word));
        }
        match rep_of(read_slot(builder, self.vars, at, self.before.get(at)?)) {
            (Some(value), rep) => Some((value, rep)),
            (None, _) => Some((code::constant(builder, self.pointer, 0), Rep::Static)),
        }
    }
    fn local_store(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        slot: u16,
        source: Register,
    ) -> Option<ir::Value> {
        let (from, at) = (usize::from(source), self.registers + usize::from(slot));
        let kind = self.before.get(from)?;
        let held = read_slot(builder, self.vars, from, kind);
        write_slot(builder, self.vars, at, kind, held);
        Some(
            rep_of(held)
                .0
                .unwrap_or_else(|| code::constant(builder, self.pointer, 0)),
        )
    }
    /// A local's slot written in the kind it holds after the step: no word where it holds none (a binding in its
    /// temporal dead zone holds no value the code reads, `bytecode::Initialized`).
    fn local_define(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        slot: u16,
        value: ir::Value,
    ) -> Option<()> {
        let at = self.registers + usize::from(slot);
        let kind = self.after.get(at)?;
        write_slot(
            builder,
            self.vars,
            at,
            kind,
            held_of(value, self.fact_of(kind)),
        );
        Some(())
    }
    /// The growth edge: its call makes room for the key among the array's words, then the headers it may have grown
    /// reload, as after any edge call (`Emitter::edge_call`).
    fn grow(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        grow: closed::ElementGrow,
        word: ir::Value,
    ) {
        code::call(
            builder,
            grow.edge,
            &[grow.array, grow.key, grow.absent, word],
        );
        reload_headers(builder, self.vars, self.before);
    }
    fn grown_values(&mut self, builder: &mut FunctionBuilder<'_>, register: Register) -> ir::Value {
        grown_values_of(builder, self.vars, usize::from(register))
    }
}

/// The length word of the growing array in frame slot `slot`, from its header.
pub(super) fn grown_length_of(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
) -> ir::Value {
    header_word(
        b,
        vars,
        slot,
        Key::GrownLength(slot),
        sealed::Place::word(GROWN_LENGTH, sealed::Held::Int32),
    )
}

/// A word of the header of the growing array in frame slot `slot`: inside a loop its variable `key` (`holds_headers`),
/// elsewhere a load from the array's record, so no header lives across the straight code between loops.
fn header_word(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    key: Key,
    place: sealed::Place,
) -> ir::Value {
    if vars.holds_headers() {
        let var = vars.get(b, key);
        return b.use_var(var);
    }
    let var = vars.get(b, Key::Pointer(slot));
    let record = b.use_var(var);
    closed::field_read(b, record, place)
}

/// The values pointer of the growing array in frame slot `slot`, from its header.
pub(super) fn grown_values_of(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
) -> ir::Value {
    header_word(
        b,
        vars,
        slot,
        Key::GrownValues(slot),
        sealed::Place::word(GROWN_VALUES, sealed::Held::Word),
    )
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
        let program = self.module.program;
        let loose = loosely(instruction);
        let null_zero = self.null_zero(state, instruction);
        let text_numbers = binary_operator_of(instruction).is_some_and(ops::reads_text_as_number);
        let constant_at = |index: usize| match program.constants.get(index)? {
            Constant::Number(number) => Some(quench_runtime::staged::Constant::untyped(
                quench_runtime::Value::number(*number),
            )),
            Constant::Null => Some(quench_runtime::staged::Constant::untyped(
                quench_runtime::Value::NULL,
            )),
            // A loose equality reads `undefined` as `null`; a strict one by its own word (`UNDEFINED_WORD`).
            Constant::Undefined if loose => Some(quench_runtime::staged::Constant::untyped(
                quench_runtime::Value::NULL,
            )),
            Constant::Undefined => Some(quench_runtime::staged::Constant::untyped(
                quench_runtime::Value::UNDEFINED,
            )),
            _ => None,
        };
        let context = DecodeContext {
            constants: &[],
            constant_at: Some(&constant_at),
            method_sites: &[],
        };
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
        // A capture store into a slot every store fills with a whole value (`SlotAt::Known`, `heap_emit::slot_plan`)
        // writes nothing at run time: its reads fold to that value, and the value is no word to hold.
        if matches!(plans.slot, Some(closed::SlotAt::Known))
            && instruction
                .op()
                .traits()
                .has(quench_runtime::bytecode::Traits::CAPTURE_STORE)
        {
            return self.jump(pc, pc + 1).map(|()| true);
        }
        let record = self.statics(state, instruction)?;
        let converted = self.converted_row(state, instruction)?;
        let after = self.after(pc)?;
        let this = self
            .kinds
            .this
            .is_pointer()
            .then(|| self.vars.get(self.b, Key::This));
        let mut homes = Registers {
            vars: &mut self.vars,
            before: state,
            after: &after,
            this,
            pointer: self.module.pointer,
            registers: self.registers,
            record,
            converted,
            loose,
            null_zero,
            text_numbers,
        };
        let stepped =
            closed::step(self.b, &mut homes, plans, instruction, context).map_err(|_| {
                let cx = self.context();
                let kind = |operand| kinds::operand(&cx, state, operand).ok();
                format!(
                    "a {} row that leaves residue on its facts {:?} ({})",
                    quench_runtime::bytecode::Op::NAMES[instruction.op() as usize],
                    [kind(instruction.operand_b()), kind(instruction.operand_c())],
                    self.site(pc)
                )
            })?;
        if let Some(atom) = self.fields.makes(pc) {
            // The stored pointer is the field's word (`field_cache`): the variable the reads after it take.
            let slot = usize::from(instruction.register_a());
            let kind = state.get(slot).ok_or("a store past the frame")?.clone();
            match (stepped.is_some(), self.read(slot, &kind)) {
                (true, Held::Pointer(word)) => {
                    let var = self.vars.get(self.b, Key::Field(atom));
                    self.b.def_var(var, word);
                }
                _ => {
                    return Err(format!(
                        "a field store of function {} pc {pc} with no pointer word",
                        self.index
                    ))
                }
            }
        }
        match stepped {
            None => Ok(false),
            Some(Stepped::Value) if returning => self
                .returned(&after, instruction.result_register())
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

    /// Realizes the control a row ended in at `pc`.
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

    fn flow(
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
    fn value_flow(&mut self, pc: usize, result: Option<Register>) -> Result<(), String> {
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
            None => return Err(format!("a conditional at {at} of function {} that no row runs", self.index)),
        }
        if meaning::is_jump(self.code[pc + 1]) && self.blocks[pc + 1].is_none() {
            self.skipped = Some(pc + 1);
        }
        Ok(())
    }

    /// The conditional that runs next after `pc` (at its successor, or at a jump's target), when it tests `result` and
    /// no handler protects it.
    fn fused(&self, pc: usize, result: Register) -> Option<usize> {
        let next = *self.code.get(pc + 1)?;
        let at = if meaning::is_jump(next) {
            next.jump_target() as usize
        } else if self.enters_elsewhere(pc + 1, pc) {
            // A fallthrough is fused only into a join another reachable edge enters: the join keeps that edge, so its
            // phi pass has a predecessor (`remove_constant_phis` rejects a join that loses its only one).
            pc + 1
        } else {
            return None;
        };
        let branch = *self.code.get(at)?;
        let conditional = (meaning::is_jump_false(branch) || meaning::is_jump_true(branch))
            && branch.register_a() == result;
        (conditional && self.handler(at).is_none() && !self.is_copy_head(at)).then_some(at)
    }

    /// Whether a reached instruction other than `from` jumps to `to`, so `to` keeps a predecessor when `from` falls
    /// through to it.
    fn enters_elsewhere(&self, to: usize, from: usize) -> bool {
        let from_enters = self.kinds.states.reached(from) && successors(from, self.code[from]).contains(&to);
        self.entries[to] > u32::from(from_enters)
    }

    /// Returns what `register` holds in the kinds `state`.
    fn returned(&mut self, state: &[Val], register: Register) -> Result<(), String> {
        let kind = super::kinds::register(state, register)?;
        let held = self.read(usize::from(register), &kind);
        self.ret(held, &kind)
    }
}

/// The pcs `instruction` at `pc` passes control to, each once.
fn successors(pc: usize, instruction: WideInstruction) -> smallvec::SmallVec<[usize; 2]> {
    let mut targets = smallvec::SmallVec::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        if !targets.contains(&next) {
            targets.push(next);
        }
    });
    targets
}

/// How many reached instructions of `code` enter each of its pcs (`Emitter::entries`), counted once per function rather
/// than by a walk of the code per question (`Emitter::enters_elsewhere`).
pub(super) fn entries(code: &[WideInstruction], states: &super::states::States) -> Vec<u32> {
    let mut entries = vec![0; code.len()];
    for (pc, instruction) in code.iter().enumerate().filter(|(pc, _)| states.reached(*pc)) {
        for next in successors(pc, *instruction) {
            if let Some(count) = entries.get_mut(next) {
                *count += 1;
            }
        }
    }
    entries
}
