//! The registers as the closed frame's homes (`closed::Homes`): each register lives in the variable of its kind
//! (`lower::Key`), read and written in the representation the kind names (`read_slot`, `write_slot`), and the staged
//! row of a step runs over them (`run_row`).
use super::super::emit::Emitter;
use super::super::kinds::{RANK_INT32, RANK_OPTIONAL, Val};
use super::super::lower::{Key, Variables};
use super::super::ops;
use super::{
    UNDEFINED_WORD, grown_values_of, held_of, read_slot, reload_headers, rep_of, write_slot,
};
use quench_layers::engine::closed::{self, ClosedPlans, Homes, Rep, Stepped};
use quench_layers::engine::closed_code::frontend::{FunctionBuilder, Variable};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{Constant, Operand, Register, WideInstruction};
use quench_runtime::staged::DecodeContext;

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
    /// What the row reads beside its operands' kinds.
    reads: Reads,
}

/// What a closed row reads beside its operands' kinds (`Registers::reads`).
pub(super) struct Reads {
    /// The home (a register, or a local past them) holding a closure whose static record a field step reads or writes,
    /// and that record's address: the closure's word for the row (`Emitter::statics`).
    pub(super) record: Option<(usize, ir::Value)>,
    /// The register a store writes from into a field or closure set that holds its value in another form, and that
    /// form (`Emitter::converted_row`).
    pub(super) converted: Option<(usize, ir::Value, Rep)>,
    /// Whether the step reads its operands loosely (`loosely`): `undefined`'s word reads as `null`'s.
    pub(super) loose: bool,
    /// Whether the step relates a `null` operand to a Number, which reads `null` as the int32 zero (`ops::null_relation`).
    pub(super) null_zero: bool,
    /// Whether the step is arithmetic that reads a text the build holds as its Number (`ops::reads_text_as_number`).
    pub(super) text_numbers: bool,
}

impl Registers<'_> {
    /// The representation a register or local of kind `kind` holds its value in.
    fn fact_of(&self, kind: &Val) -> Rep {
        match kind {
            kind if kind.held_pair() => Rep::Static,
            Val::Null => Rep::Word,
            kind if kind.is_pointer() => Rep::Word,
            Val::Boolean => Rep::Byte,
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
    Some(match super::super::kinds::number_kind(number) {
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
            Val::Null if self.reads.null_zero => {
                Some((code::constant(builder, ir::types::I32, 0), Rep::Int32))
            }
            Val::Null => Some((code::constant(builder, self.pointer, 0), Rep::Word)),
            Val::Text(text) if self.reads.text_numbers => text_number_word(builder, &text.get()),
            Val::Undefined => {
                let word = if self.reads.loose { 0 } else { UNDEFINED_WORD };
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
    /// A non-null object's address (an instance, an error record) is a direct object's; a text or concatenation
    /// the build holds whole is a string. A union of classes is direct objects, which a nullable one reads as
    /// `null` or an object only where the row reads loosely (`read`): the word of a strict read may be `undefined`.
    fn proven_type(&self, register: Register) -> Option<quench_runtime::typed_ir::Type> {
        use quench_runtime::typed_ir::Type;
        match self.before.get(usize::from(register))? {
            Val::Object(_) | Val::Failure | Val::Union(_, false) => {
                Some(Type::DIRECT_OBJECT_FAMILY)
            }
            Val::Union(_, true) if self.reads.loose => Some(Type::NULLABLE_DIRECT_OBJECT),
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
        if let Some((_, record)) = self.reads.record.filter(|(register, _)| *register == slot) {
            return Some((record, Rep::Word));
        }
        if let Some((_, word, rep)) = self
            .reads
            .converted
            .filter(|(register, ..)| *register == slot)
        {
            return Some((word, rep));
        }
        let kind = self.before.get(slot)?;
        if let Some(known) = self.known_word(builder, kind) {
            return known;
        }
        let (value, rep) = rep_of(read_slot(builder, self.vars, slot, kind));
        let value = value?;
        if self.reads.loose && kind.holds_undefined() {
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
        if let Some((_, record)) = self.reads.record.filter(|(home, _)| *home == at) {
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
    fn grow(&mut self, builder: &mut FunctionBuilder<'_>, grow: closed::ElementGrow) {
        code::quiet_call(builder, grow.edge, &[grow.array, grow.key, grow.absent]);
        reload_headers(builder, self.vars, self.before);
    }
    fn grown_values(&mut self, builder: &mut FunctionBuilder<'_>, register: Register) -> ir::Value {
        grown_values_of(builder, self.vars, usize::from(register))
    }
}

impl Emitter<'_, '_> {
    /// Runs the instruction at `pc` by its staged row over the registers as homes (`closed::step`), with its property
    /// `plans`: `state` holds its operands' kinds and `after` its results'. `None` where no closed row is the
    /// instruction's.
    pub(super) fn run_row(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        plans: ClosedPlans,
        after: &[Val],
        reads: Reads,
    ) -> Result<Option<Stepped>, String> {
        let constant_at = constant_reader(self.module.program, reads.loose);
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
            after,
            this,
            pointer: self.module.pointer,
            registers: self.registers,
            reads,
        };
        closed::step(self.b, &mut homes, plans, instruction, context).map_err(|_| {
            format!(
                "a {} row that leaves residue on its facts (function {} pc {pc})",
                quench_runtime::bytecode::Op::NAMES[instruction.op() as usize],
                self.index
            )
        })
    }
}

/// The constant at `index` of `program` as the staged rows read it: `undefined` reads as `null` in a loose step, and by
/// its own word otherwise.
fn constant_reader(
    program: &ResidualProgram,
    loose: bool,
) -> impl Fn(usize) -> Option<quench_runtime::staged::Constant> + '_ {
    move |index: usize| match program.constants.get(index)? {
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
    }
}
