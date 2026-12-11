//! The registers as the closed frame's homes: each register or local is read in the representation its kind names, and
//! written in the kinds after the step (`Registers`, `closed::Homes`).
use super::super::kind_slots;
use super::super::kinds::{RANK_INT32, RANK_OPTIONAL, Val};
use super::super::lower::Variables;
use super::super::ops;
use super::slots::{grown_values_of, read_slot, reload_headers, write_slot};
use super::{UNDEFINED_WORD, held_of, rep_of};
use quench_layers::engine::closed::{self, Homes, Rep};
use quench_layers::engine::closed_code::{
    self as code,
    frontend::{FunctionBuilder, Variable},
    ir,
};
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::abstract_frame::Slot;

/// The registers as homes: read in the kinds before the step, written in the kinds after it.
pub(super) struct Registers<'v> {
    pub(super) vars: &'v mut Variables,
    pub(super) before: &'v [Val],
    pub(super) after: &'v [Val],
    /// The variable of the function's object `this`, where it has one.
    pub(super) this: Option<Variable>,
    /// The machine's address type, `null`'s word (0).
    pub(super) pointer: ir::Type,
    /// The function's registers: its environment locals are the frame slots past them.
    pub(super) registers: usize,
    /// The home (a register, or a local past them) holding a closure whose static record a field step reads or writes, and that record's
    /// address: the closure's word for the row (`Emitter::statics`).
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
        kind.and_then(|kind| kind_slots::slot_of(kind, rep))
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
