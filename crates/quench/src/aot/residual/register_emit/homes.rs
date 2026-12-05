//! The registers of a residual function as the closed frame's homes (`closed::Homes`): each read and write of a
//! register or local goes to its variable in the representation its kind names, and a row runs over them (`run_row`).
use super::*;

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
        // `null`'s word is 0, `undefined`'s `UNDEFINED_WORD`, which a loose read takes as 0.
        match kind {
            Val::Null if self.null_zero => {
                return Some((code::constant(builder, ir::types::I32, 0), Rep::Int32));
            }
            Val::Null => return Some((code::constant(builder, self.pointer, 0), Rep::Word)),
            Val::Undefined => {
                let word = if self.loose { 0 } else { UNDEFINED_WORD };
                return Some((code::constant(builder, self.pointer, word), Rep::Word));
            }
            _ => {}
        }
        // A boolean the build knows is its byte where a row reads it (a store to a boolean field).
        if let Val::Bool(value) = kind {
            return Some((
                code::constant(builder, ir::types::I8, i64::from(*value)),
                Rep::Byte,
            ));
        }
        let (value, rep) = rep_of(read_slot(builder, self.vars, slot, kind));
        let value = value?;
        if self.loose && kind.objects_or_undefined() {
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
    fn grow(&mut self, builder: &mut FunctionBuilder<'_>, grow: closed::ElementGrow) {
        code::quiet_call(builder, grow.edge, &[grow.array, grow.key, grow.absent]);
        reload_headers(builder, self.vars, self.before);
    }
    fn grown_values(&mut self, builder: &mut FunctionBuilder<'_>, register: Register) -> ir::Value {
        grown_values_of(builder, self.vars, usize::from(register))
    }
}

impl Emitter<'_, '_> {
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

    /// Runs the row at `pc` over the registers (`closed::step`) with the constants it reads, and defines a field
    /// store's pointer word for the reads after it; `None` where no closed row is the instruction's.
    pub(super) fn run_row(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        plans: ClosedPlans,
        after: &[Val],
    ) -> Result<Option<Stepped>, String> {
        let program = self.module.program;
        let (loose, null_zero) = (loosely(instruction), self.null_zero(state, instruction));
        let constant_at = |index: usize| row_constant(program.constants.get(index), loose);
        let context = DecodeContext {
            constants: &[],
            constant_at: Some(&constant_at),
            method_sites: &[],
        };
        let record = self.statics(state, instruction)?;
        let converted = self.converted_row(state, instruction)?;
        let this_pointer = self.kinds.this.is_pointer();
        let this = this_pointer.then(|| self.vars.get(self.b, Key::This));
        let mut homes = Registers {
            vars: &mut self.vars,
            before: state,
            after,
            this,
            pointer: self.module.pointer,
            registers: self.registers,
            record,
            converted,
            loose,
            null_zero,
        };
        let stepped = closed::step(self.b, &mut homes, plans, instruction, context)
            .map_err(|_| residue_error(pc, instruction, self.index))?;
        self.define_stored_field(pc, state, instruction, stepped.is_some())?;
        Ok(stepped)
    }

    /// Defines the field a store at `pc` makes from the pointer word the row stored: the variable the reads after it
    /// take (`field_cache`). A field store with no pointer word is a residual error.
    fn define_stored_field(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        stored: bool,
    ) -> Result<(), String> {
        let Some(atom) = self.fields.makes(pc) else {
            return Ok(());
        };
        let slot = usize::from(instruction.register_a());
        let kind = state.get(slot).ok_or("a store past the frame")?.clone();
        match (stored, self.read(slot, &kind)) {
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
}

/// The constant a row reads, where a loose step reads `undefined` as `null` (`loosely`).
fn row_constant(
    constant: Option<&Constant>,
    loose: bool,
) -> Option<quench_runtime::staged::Constant> {
    match constant? {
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

/// The error of a row that leaves residue on its facts, which no closed row may (`closed::step`).
fn residue_error(pc: usize, instruction: WideInstruction, function: u32) -> String {
    format!(
        "a {} row that leaves residue on its facts (function {function} pc {pc})",
        quench_runtime::bytecode::Op::NAMES[instruction.op() as usize],
    )
}
