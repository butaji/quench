//! The closed-world projection (AOT, `Division::Frozen`): the staged rows on the `Emit` stage over a
//! frame whose register facts are the closed program's Static facts. A tier names the operation and
//! its facts (`staged::numeric::binary_operation` decides what an operator means, the facts pick its
//! domain and overflow mode); the row is the meaning, emitted (Futamura's first projection). The
//! frame keeps its registers where the caller does (`Homes`), each in the representation its fact
//! names, and answers every operand from its fact with no guard (rule 1, fact elimination). A guard
//! a row still emits jumps to the frame's miss block, and a projection with a reachable miss is no
//! Jones-optimal residual: it is refused, so the caller keeps nothing a Static fact decides.

use super::*;
use crate::compiled::object_slots::Emit;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{Operand, Register, WideInstruction};
use quench_runtime::staged::DecodeContext;
use quench_runtime::staged::NumericStage as _;
use quench_runtime::staged::{
    self as staged, Float64, Int32, IntFact, NumberFact, NumberOperation,
};

mod element_grow;
pub use element_grow::ElementGrow;
use element_grow::{store_past_length, write_element};

/// The representation a closed register holds its value in, which its Static fact names: an int32 as
/// `i32`, a binary64 as `f64`, an int32 or `undefined`/`null` as a word (`Optional`: the int32 sign-extended, absent
/// `closed_code::ABSENT_INT32`), an object's address (or 0 for `null`) as a word, a boolean as a byte; a value the
/// build knows, or one no single word holds, is no register word at all (`Static`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rep {
    Int32,
    Float64,
    Optional,
    Word,
    Byte,
    Static,
}

/// Where the caller keeps a closed function's registers and constants: each a value of the
/// representation its fact names.
pub trait Homes {
    /// The representation `register` holds before the step.
    fn fact(&self, register: Register) -> Rep;
    /// The type `register`'s value is proven to have where its representation does not name it (an object's
    /// address, a string the build holds whole), `None` where nothing finer than the representation is known.
    fn proven_type(&self, _register: Register) -> Option<quench_runtime::typed_ir::Type> {
        None
    }
    /// `operand`'s value and representation (a register's, or a constant's), `None` where no word holds it.
    fn read(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        operand: Operand,
    ) -> Option<(ir::Value, Rep)>;
    /// Defines `register` as `value` of representation `rep`.
    fn write(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        register: Register,
        value: ir::Value,
        rep: Rep,
    );
    /// Defines `destination` as whatever `source` holds, in every word it takes: the word copied, `None`
    /// where it is no single word.
    fn copy(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        destination: Register,
        source: Register,
    ) -> Option<ir::Value>;
    /// The function's `this`, an object's address, where it has one (a Static fact: no bound test).
    fn this(&mut self, _builder: &mut FunctionBuilder<'_>) -> Option<ir::Value> {
        None
    }
    /// Environment local `slot`, which the caller keeps in a frame slot (a closed function's environment,
    /// scalar-replaced): its word and representation (`Rep::Static` and no meaningful word for a value the
    /// build holds whole), `None` where it keeps no such slot.
    fn local_load(
        &mut self,
        _builder: &mut FunctionBuilder<'_>,
        _slot: u16,
    ) -> Option<(ir::Value, Rep)> {
        None
    }
    /// Copies register `source` into local `slot`'s frame slot, with every fact it carries: the word copied
    /// (no meaningful word for a value the build holds whole).
    fn local_store(
        &mut self,
        _builder: &mut FunctionBuilder<'_>,
        _slot: u16,
        _source: Register,
    ) -> Option<ir::Value> {
        None
    }
    /// Defines local `slot`'s frame slot as `value`, in the representation the slot's fact after the step
    /// names (nothing for a slot that holds no word, as one in its temporal dead zone).
    fn local_define(
        &mut self,
        _builder: &mut FunctionBuilder<'_>,
        _slot: u16,
        _value: ir::Value,
    ) -> Option<()> {
        None
    }
    /// Calls the growth edge of a growing array's store past its length (`ElementGrow`), which makes room for the key;
    /// the caller reloads the headers the call may have moved.
    fn grow(&mut self, builder: &mut FunctionBuilder<'_>, grow: ElementGrow);
    /// The values word of the growing array in `register`, read where the store writes (after any `grow`).
    fn grown_values(&mut self, builder: &mut FunctionBuilder<'_>, register: Register) -> ir::Value;
}

/// Where a field read of the running instruction is, by the closed program's layout facts: a sealed
/// record's place, or a value the caller already holds (a method or prototype the build knows, `None`,
/// or a host value it read at the edge) with its representation.
#[derive(Debug, Clone, Copy)]
pub enum FieldAt {
    Sealed(staged::sealed::Place),
    Known(Option<(ir::Value, Rep)>),
}

/// Where a field store of the running instruction goes: a sealed record's place, or nowhere (a store
/// the build made, a prototype's method).
#[derive(Debug, Clone, Copy)]
pub enum StoreAt {
    Sealed(staged::sealed::Place),
    Folded,
}

/// Where an element read of a closed array literal is: its word in the sealed array at the fixed index, at
/// the place past the word the key's int32 indexes (a key its fact bounds into the literal: `Indexed`, the
/// place's offset from that word), or the value the caller already holds (an element it keeps in a
/// variable, defined once and never written after).
#[derive(Debug, Clone, Copy)]
pub enum ElementAt {
    Sealed(staged::sealed::Place),
    Indexed(staged::sealed::Place),
    /// The element at the index another register holds, at `element` past it: a key that is that register plus a
    /// constant (`element`'s offset its words), whose read shares the register's scaled address.
    Offset {
        element: staged::sealed::Place,
        key: Register,
        /// A growing array's values' address (`Through`), else the literal's own words.
        through: Option<ir::Value>,
    },
    /// The element at the index of a growing array, whose record holds its values' address at `values`: the
    /// element at that index of those values, at `element`.
    Through {
        values: ir::Value,
        element: staged::sealed::Place,
    },
    Known(ir::Value, Rep),
    /// The element a covered access of a fast loop copy reads at its stepped address (`StepAt`), at `element`.
    Stepped {
        step: StepAt,
        element: staged::sealed::Place,
    },
    /// The element at a key that is an int32 in the literal's bounds or absent (`undefined` or `null`, which name no
    /// element, so the read is `undefined`): the word at `index` (the key's int32, 0 where it is absent, which every
    /// literal of a word holds; a growing array's unclamped, read only where `present` holds), and `absent`, the word
    /// the result holds for `undefined`, where `present` is false. A growing array's (`through`, its record's place
    /// of its values' address) reads among those values.
    Optional {
        element: staged::sealed::Place,
        index: ir::Value,
        present: ir::Value,
        absent: Absent,
        through: Option<ir::Value>,
    },
}

/// The word a planned read holds where its key is absent: `undefined`'s word of a pointer type, or a Number's NaN. The
/// plan names it; the read builds it on the path the key is absent on, so the in-range path holds no constant.
#[derive(Debug, Clone, Copy)]
pub enum Absent {
    Word(ir::Type, i64),
    Nan,
}

impl Absent {
    fn ty(self) -> ir::Type {
        match self {
            Absent::Word(ty, _) => ty,
            Absent::Nan => ir::types::F64,
        }
    }

    /// Whether a read of an int32 `element` that holds this word where its key names no element defines the
    /// int32-or-absent word (`Rep::Optional`): the int32 sign-extended where it reads one, this absent word else.
    fn widens(self, element: staged::sealed::Place) -> bool {
        element.held == staged::sealed::Held::Int32 && matches!(self, Absent::Word(ty, _) if ty == ir::types::I64)
    }

    fn materialize(self, builder: &mut FunctionBuilder<'_>) -> ir::Value {
        match self {
            Absent::Word(ty, word) => closed_code::constant(builder, ty, word),
            Absent::Nan => closed_code::number(builder, f64::NAN),
        }
    }
}

/// A slot of an environment record (`ClosedPlans::slot`): the record `links` parent links out from `record` (each
/// link the record's word 0) holds it at `place`, a stored int32 widening to the binary64 it holds where `widen`;
/// `Known` where every value the slot holds is one the build holds whole, so nothing is read or written.
#[derive(Debug, Clone, Copy)]
pub enum SlotAt {
    Sealed {
        record: ir::Value,
        links: u16,
        place: staged::sealed::Place,
        widen: bool,
    },
    Known,
}

/// An element definition of a closed array literal: its word in the sealed array, whether the value is an
/// int32 the element holds as a binary64, and the variable the caller keeps the element in, if any.
#[derive(Debug, Clone, Copy)]
pub struct ElementWrite {
    pub place: staged::sealed::Place,
    pub widen: bool,
    pub kept: Option<cranelift_frontend::Variable>,
}

/// An indexed store into a closed array literal (`SetIndex`) at a key its fact bounds into the literal: the
/// element's place past the word the key's int32 indexes, and whether the value is an int32 the element holds
/// as a binary64. The literal's elements are joined over every store, so no read keeps one in a variable.
#[derive(Debug, Clone, Copy)]
pub struct ElementStore {
    pub place: staged::sealed::Place,
    pub widen: bool,
    /// A growing array's store: the element at the key among the values its header holds in `through`, read after the
    /// value is computed and after any growth.
    pub through: Option<Register>,
    /// The growth a key past the array's length needs, checked at the store after its value is computed.
    pub grow: Option<ElementGrow>,
    /// A covered store the fast copy addresses from its counter (`StepAt`): no key, no growth, no `through`.
    pub step: Option<StepAt>,
}

/// A covered access the fast copy addresses from its loop counter: `address` is the array's elements advanced by the
/// key's entry offset (in bytes), and the key is `address` plus the counter register `index`'s int32 scaled by the element
/// size, so the access needs no key register of its own.
#[derive(Debug, Clone, Copy)]
pub struct StepAt {
    pub address: ir::Value,
    pub index: Register,
}

/// The plans of the running instruction, which the caller reads off its layout facts: at most one
/// field read and one store (`staged::PlanSource`), since a step is one instruction, and whether the
/// caller realizes the call the instruction names (`call`: a closed function or a host edge it knows), and
/// whether the operands' facts decide a generic step's domain (`generic`: a comparison of two numbers or two
/// objects' addresses).
#[derive(Clone, Copy, Default)]
pub struct ClosedPlans {
    pub field: Option<FieldAt>,
    pub store: Option<StoreAt>,
    pub call: bool,
    pub generic: bool,
    /// The Number operation a numeric operator is on its operands' facts (`NumericFrame::number_by_facts`).
    pub number: Option<NumberOperation>,
    /// The operands' facts type the Number row binary64 (an int32 update whose range leaves int32): its
    /// int32 operand reads decline, so the row takes its binary64 arm.
    pub float: bool,
    /// Every binary64 operand of the bitwise operator is within int32's range (a truncation is its ToInt32, NaN as 0): its
    /// ToInt32 is the truncation alone (`staged::int32::truncated_int32`), with no range or exactness test.
    pub truncated: bool,
    /// The row's environment steps (`CallOut::LoadEnvLocal`, `StoreEnvLocal`) and frame-local rows are the
    /// caller's frame slots (`Homes::local_load`, `local_store`): a closed function's environment is
    /// scalar-replaced into its frame, as its own locals are.
    pub environment: bool,
    /// The definite-initialization fact of the running function (`bytecode::Initialized`), proven at the edge:
    /// a checked local row on a slot it holds is the plain row (`Operation::initialized`), with no test.
    pub initialized: Option<quench_runtime::bytecode::InitializedSlot>,
    /// The Static truthiness of a conditional jump's register (a value the build holds whole, as `undefined` or
    /// a closure): the jump is decided (`Operation::decided`), with no test.
    pub truth: Option<bool>,
    /// The environment slot an environment-local or capture row reads or writes (`SlotAt`): a function whose
    /// closures share its locals keeps them in a record, as each closure's captures read them.
    pub slot: Option<SlotAt>,
    /// The row reads the closed function's `this`, an object the caller holds (`Homes::this`): `LoadThis`.
    pub this: bool,
    /// The address of the array literal the instruction allocates, where the caller placed it (an arena or a
    /// stack slot, by the literal's lifetime): the row's allocation is that word (`Frame::allocate_value`).
    pub allocated: Option<ir::Value>,
    /// The element an indexed read reads (`ElementFrame::planned_element`).
    pub element_read: Option<ElementAt>,
    /// The element a literal's definition writes (`Frame::define_element`).
    pub element_write: Option<ElementWrite>,
    /// The element an indexed store writes (`ElementFrame::planned_element_store`).
    pub element_store: Option<ElementStore>,
    /// The value of the VM step a row leaves to its frame (`CallOut::Unary`, `Binary`, `LoadElement`), which
    /// the caller computed at the program's edge (a host string's Number, a concatenation it holds as Static
    /// pieces): the row's general arm takes it in place of a VM (`NumericFrame::general_operators`).
    pub host: Option<(ir::Value, Rep)>,
    /// The ReferenceError a read of a name no binding holds raises, which the caller built at the program's edge: the
    /// name is unbound (`GlobalBinding::Unbound`), and the row raises the error.
    pub unbound: Option<ir::Value>,
    /// The row is a branch table whose selector the caller holds as an int32 (a dense `switch`'s, `IntCaseIndex`):
    /// it ends in `Flow::Table`.
    pub table: bool,
    /// An `await` resumes at once with the value it awaits, which the caller proved settled with nothing else
    /// pending (`Operation::resumed`): the row is the value's move.
    pub resumes: bool,
    /// The running loop's iterator closes on its own path, which the caller proved holds no abrupt exit: the cleanup
    /// entry is the caller's Static fact, and `IteratorCleanupPush` and `IteratorCleanupPop` emit nothing.
    pub cleanup: bool,
    /// How the operator reads an operand that may be `undefined` or `null` (`Absence`), as the caller's facts name it.
    pub absence: Absence,
}

/// How an operator reads a Number operand that may be absent: a Number-or-absent binary64 holds `undefined` as NaN and
/// `null` as `closed_code::NULL_NUMBER`, an int32-or-absent word as `ABSENT_INT32` and `NULL_INT32`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Absence {
    /// As NaN, which no number equals: an operator with no absent operand, or an equality with one.
    #[default]
    Nan,
    /// `null` as 0, `undefined` as NaN: a relation or arithmetic (`closed_code::null_as_zero`).
    NullZero,
    /// An equality of two operands that may both be absent (`staged::compare::PairFact::Absent`).
    Equal,
}

impl staged::property::PlanSource for ClosedPlans {
    fn field_plan(
        &self,
        _lookup: quench_runtime::bytecode::FieldLookup,
    ) -> Option<staged::property::FieldPlan<'_>> {
        Some(match self.field? {
            FieldAt::Sealed(place) => staged::property::FieldPlan::Sealed(place),
            FieldAt::Known(_) => staged::property::FieldPlan::Known,
        })
    }
    fn store_plan(&self, _site: u16) -> Option<staged::property::StorePlan<'_>> {
        Some(match self.store? {
            StoreAt::Sealed(place) => staged::property::StorePlan::Sealed(place),
            StoreAt::Folded => staged::property::StorePlan::Folded,
        })
    }
}

impl ClosedPlans {
    /// The value and representation a field read defines, where this plan reads one (a step's word
    /// that the row did not define itself).
    fn defined(&self, word: ir::Value) -> Option<(ir::Value, Rep)> {
        // A Number row defines its destination itself, in the representation of its domain.
        if self.number.is_some() {
            return None;
        }
        match self.element_read {
            Some(
                ElementAt::Sealed(place)
                | ElementAt::Indexed(place)
                | ElementAt::Offset { element: place, .. }
                | ElementAt::Through { element: place, .. }
                | ElementAt::Stepped { element: place, .. },
            ) => {
                return Some((word, held_rep(place.held)));
            }
            Some(ElementAt::Optional { element, absent, .. }) if absent.widens(element) => {
                return Some((word, Rep::Optional));
            }
            Some(ElementAt::Optional { element: place, .. }) => return Some((word, held_rep(place.held))),
            Some(ElementAt::Known(_, rep)) => return Some((word, rep)),
            None => {}
        }
        match self.field? {
            FieldAt::Sealed(place) => Some((word, held_rep(place.held))),
            FieldAt::Known(held) => Some(held.unwrap_or((word, Rep::Static))),
        }
    }
}

/// A guard a row emitted on a Static fact: the projection leaves residue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Residue;

/// Where a step's control goes, which the caller's blocks realize: the jump target, the jump target
/// where a condition holds (else the next instruction), or out of the function with a register.
#[derive(Debug, Clone, Copy)]
pub enum Flow {
    Jump,
    Branch(ir::Value),
    Return(Register),
    /// `Throw` of the value in the register, which the caller raises to its handler.
    Raise(Register),
    /// A branch table (`WasmBranchTable`): the int32 selector picks one of the entries, the jump records after the
    /// table, the last one for any selector past the cases (`table`, which the caller realizes).
    Table(ir::Value, u32),
}

/// The register frame of a closed function (`staged::Frame` over `Emit`): its registers the caller's
/// homes, its facts their representations, Static. A row that reads a register no word holds marks
/// the frame `residue`.
struct ClosedFrame<'h, H: Homes> {
    homes: &'h mut H,
    miss: ir::Block,
    residue: bool,
    plans: ClosedPlans,
    /// The call site the row decoded and handed to the caller (`CallFrame::call_helper`).
    called: Option<staged::Invocation>,
    /// The program's constants, which a constant operand names.
    context: DecodeContext<'h>,
}

impl<H: Homes> ClosedFrame<'_, H> {
    /// The element of the words at `array` at the int32 `key`, read at `place` past that element's address.
    fn keyed_read(
        &mut self,
        stage: &mut Emit<'_, '_>,
        array: ir::Value,
        key: Operand,
        place: staged::sealed::Place,
    ) -> Option<ir::Value> {
        let (index, Rep::Int32) = self.operand(stage, key)? else {
            return None;
        };
        let address = staged::sealed::element(stage, array, index);
        Some(staged::sealed::read_element(stage, address, place))
    }

    /// `operand`'s word and representation: a register's from its home, a constant's by its value.
    fn operand(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<(ir::Value, Rep)> {
        if operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant) {
            if let Some(constant) = self
                .context
                .constant_at
                .and_then(|at| at(usize::from(operand.payload())))
            {
                return Some(constant_word(stage, constant.value))
                    .filter(|(_, rep)| *rep != Rep::Static);
            }
        }
        self.homes.read(stage.builder, operand)
    }
    /// Whether `operand` is a direct object or `null` by its type: a register the frame types so, or a constant
    /// `null`. A constant `undefined` is another word, which a loose equality reads as `null`
    /// (`staged::compare::loosely_nullish`), so its compare is no words' identity.
    fn object_or_null(&self, operand: Operand) -> bool {
        if operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant) {
            return self
                .context
                .constant_at
                .and_then(|at| at(usize::from(operand.payload())))
                .is_some_and(|constant| constant.value.is_null());
        }
        let Some(register) = operand.register_index() else {
            return false;
        };
        self.homes.proven_type(register).is_some_and(|ty| {
            ty.is_subtype(quench_runtime::typed_ir::Type::DIRECT_OBJECT_FAMILY)
                || ty.is_subtype(quench_runtime::typed_ir::Type::NULLABLE_DIRECT_OBJECT)
        })
    }
    /// The word of a register a row reads, or residue (and a placeholder) where no word holds it.
    /// The record holding the planned environment slot (`SlotAt::Sealed`), out `links` parent links, and its place.
    fn slot_record(
        &mut self,
        stage: &mut Emit<'_, '_>,
    ) -> Option<(ir::Value, staged::sealed::Place, bool)> {
        let SlotAt::Sealed {
            record,
            links,
            place,
            widen,
        } = self.plans.slot?
        else {
            return None;
        };
        let parent = staged::sealed::Place::word(0, staged::sealed::Held::Word);
        let mut record = record;
        for _ in 0..links {
            record = staged::sealed::read(stage, record, parent);
        }
        Some((record, place, widen))
    }
    /// The planned environment slot's value: its word at its place, or nothing for one the build holds whole.
    fn slot_read(&mut self, stage: &mut Emit<'_, '_>) -> Option<(ir::Value, Rep)> {
        if let SlotAt::Known = self.plans.slot? {
            return Some((stage.constant(0), Rep::Static));
        }
        let (record, place, _) = self.slot_record(stage)?;
        let word = staged::sealed::read(stage, record, place);
        let rep = held_rep(place.held);
        Some((byte_of(stage.builder, word, rep), rep))
    }
    /// Writes `value` to the planned environment slot, widened where its place holds a binary64.
    fn slot_write(&mut self, stage: &mut Emit<'_, '_>, value: ir::Value) -> Option<()> {
        if let SlotAt::Known = self.plans.slot? {
            return Some(());
        }
        let (record, place, widen) = self.slot_record(stage)?;
        let value = if widen { widened(stage, value, place.held) } else { value };
        staged::sealed::write(stage, record, place, value);
        Some(())
    }
    fn word(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        match self.operand(stage, Operand::register(register)) {
            Some((word, _)) => word,
            None => {
                self.residue = true;
                stage.constant(0)
            }
        }
    }

    /// Stores `word` at the element of a stepped access: its address is `step`'s, at the int32 `step.index`.
    fn stepped_store(
        &mut self,
        stage: &mut Emit<'_, '_>,
        step: StepAt,
        place: staged::sealed::Place,
        word: ir::Value,
    ) -> Option<ir::Value> {
        let (index, Rep::Int32) = self.operand(stage, Operand::register(step.index))? else {
            return None;
        };
        let address = staged::sealed::element_signed(stage, step.address, index);
        staged::sealed::write_element(stage, address, place, word);
        Some(word)
    }
}

/// A constant's word and representation by its value alone: an int32 (not -0) as `i32`, any other
/// number as `f64`, `null` as the word 0; anything else is Static, no word.
// HAND-WRITTEN [emits machine code by hand]
// Why: chooses how a constant becomes a machine word by hand, matching number and string values for the emitter.
// Delete by: a constant projection on the staged row, run through compiled/emit_machine, should give the word; this match goes.
fn constant_word(stage: &mut Emit<'_, '_>, value: quench_runtime::Value) -> (ir::Value, Rep) {
    match value.as_number() {
        Some(number)
            if number == f64::from(number as i32)
                && !(number == 0.0 && number.is_sign_negative()) =>
        {
            (
                stage
                    .builder
                    .ins()
                    .iconst(ir::types::I32, i64::from(number as i32)),
                Rep::Int32,
            )
        }
        Some(number) => (stage.builder.ins().f64const(number), Rep::Float64),
        None if value.is_null() => (stage.constant(0), Rep::Word),
        None if value.is_undefined() => (
            stage.constant(closed_code::UNDEFINED_WORD as u64),
            Rep::Word,
        ),
        None => (stage.constant(0), Rep::Static),
    }
}

impl<H: Homes> staged::Frame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    type Fact = Rep;
    type Control = Flow;

    fn fact(&self, register: Register) -> Rep {
        self.homes.fact(register)
    }
    /// A register's type is the representation its fact names: an int32 or a binary64 is a Number.
    fn register_type(&self, register: Register) -> Option<quench_runtime::typed_ir::Type> {
        match self.homes.fact(register) {
            Rep::Int32 => Some(quench_runtime::typed_ir::Type::INT32),
            Rep::Float64 | Rep::Optional => Some(quench_runtime::typed_ir::Type::NUMBER),
            Rep::Word | Rep::Static => self.homes.proven_type(register),
            Rep::Byte => None,
        }
    }
    fn read(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        self.word(stage, register)
    }
    fn write(&mut self, stage: &mut Emit<'_, '_>, register: Register, word: ir::Value, fact: Rep) {
        self.homes.write(stage.builder, register, word, fact);
    }
    fn move_register(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        source: Register,
    ) -> ir::Value {
        match self.homes.copy(stage.builder, destination, source) {
            Some(word) => word,
            None => stage.constant(0),
        }
    }
    fn this(&mut self, _stage: &mut Emit<'_, '_>) -> ir::Value {
        unreachable!("a closed register row reads no this")
    }
    /// A closed function's object `this` is the word the caller holds for it: no test.
    fn this_value(&mut self, stage: &mut Emit<'_, '_>) -> Option<(ir::Value, Rep)> {
        if !self.plans.this {
            return None;
        }
        Some((self.homes.this(stage.builder)?, Rep::Word))
    }
    fn define_this(&mut self, _stage: &mut Emit<'_, '_>, _destination: Register, _this: ir::Value) {
        unreachable!("a closed register row reads no this")
    }
    fn constant(
        &mut self,
        stage: &mut Emit<'_, '_>,
        constant: staged::Constant,
    ) -> (ir::Value, Rep) {
        constant_word(stage, constant.value)
    }
    /// A boolean's truthiness is its byte; a word's (an object's address, 0 for `null`) and an int32's whether it is
    /// not 0; a binary64's whether it is neither 0 nor NaN (`number_machine::number_truthy`); a value the build holds
    /// whole has no word here.
    fn truthiness(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> Option<ir::Value> {
        match self.operand(stage, Operand::register(register))? {
            (word, Rep::Byte) => Some(word),
            (word, Rep::Word | Rep::Int32) => Some(stage.ne_imm(word, 0u64)),
            // An absent int32's word has a low half of 0 (`closed_code::ABSENT_INT32`), so the low half decides.
            (word, Rep::Optional) => {
                let int32 = stage.builder.ins().ireduce(ir::types::I32, word);
                Some(stage.ne_imm(int32, 0u64))
            }
            (number, Rep::Float64) => Some(quench_runtime::staged::number_machine::number_truthy(
                stage, number,
            )),
            (_, Rep::Static) => None,
        }
    }
    fn branch(&mut self, _stage: &mut Emit<'_, '_>, condition: ir::Value) -> Flow {
        Flow::Branch(condition)
    }
    fn jump(&mut self, _stage: &mut Emit<'_, '_>) -> Flow {
        Flow::Jump
    }
    fn branch_table(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        index: ir::Value,
        entries: u32,
    ) -> Option<Flow> {
        Some(Flow::Table(index, entries))
    }
    fn boolean(&mut self, _stage: &mut Emit<'_, '_>, condition: ir::Value) -> (ir::Value, Rep) {
        (condition, Rep::Byte)
    }
    fn ret(&mut self, _stage: &mut Emit<'_, '_>, register: Register) -> Option<Flow> {
        Some(Flow::Return(register))
    }
    /// A closed function's throw completes the frame with the value, which the caller raises (`Flow::Raise`).
    fn raise(&mut self, _stage: &mut Emit<'_, '_>, source: Register) -> Option<Flow> {
        Some(Flow::Raise(source))
    }
    /// A loop whose iterator closes on its own path keeps its cleanup entry as the caller's fact (`ClosedPlans::cleanup`).
    fn iterator_push(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        _iterator: Register,
        _done: Register,
    ) -> Option<()> {
        self.plans.cleanup.then_some(())
    }
    fn iterator_pop(&mut self, _stage: &mut Emit<'_, '_>) -> Option<()> {
        self.plans.cleanup.then_some(())
    }
    /// An array literal is the word the caller placed it at (`ClosedPlans::allocated`).
    fn allocate_value(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        _allocation: staged::Allocation,
        _proof: EmitProof,
    ) -> Option<ir::Value> {
        let word = self.plans.allocated?;
        self.homes
            .write(stage.builder, destination, word, Rep::Word);
        Some(word)
    }
    /// An element definition is one store at its sealed place (`ClosedPlans::element_write`), and the
    /// caller's variable for it where it keeps one.
    fn define_element(
        &mut self,
        stage: &mut Emit<'_, '_>,
        array: ir::Value,
        _index: u32,
        value: ir::Value,
    ) -> Option<()> {
        let write = self.plans.element_write?;
        let value = if write.widen { widened(stage, value, write.place.held) } else { value };
        staged::sealed::write_element(stage, array, write.place, value);
        if let Some(kept) = write.kept {
            stage.builder.def_var(kept, value)
        }
        Some(())
    }
    /// There is no VM: an environment local's load is the caller's frame slot (`ClosedPlans::environment`).
    fn vm_step(
        &mut self,
        stage: &mut Emit<'_, '_>,
        call: staged::CallOut,
        _result: Option<Register>,
    ) -> Option<(ir::Value, Rep)> {
        match call {
            staged::CallOut::LoadEnvLocal { .. } if self.plans.slot.is_some() => {
                self.slot_read(stage)
            }
            staged::CallOut::LoadEnvLocal { slot } if self.plans.environment => {
                self.homes.local_load(stage.builder, slot)
            }
            _ => self.plans.host,
        }
    }
    fn environment_copy(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        source: Register,
    ) -> Option<()> {
        // A slot every store fills with a value the build holds whole keeps no word: nothing to read or write.
        if let Some(SlotAt::Known) = self.plans.slot {
            return Some(());
        }
        if self.plans.slot.is_some() {
            let value = self.word(stage, source);
            return self.slot_write(stage, value);
        }
        if !self.plans.environment {
            return None;
        }
        self.homes
            .local_store(stage.builder, slot, source)
            .map(|_| ())
    }
    /// A capture is its environment slot (`ClosedPlans::slot`); a root binding is no closed function's.
    fn capture_slot(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _depth: u16,
        _slot: u16,
        root: bool,
    ) -> Option<(ir::Value, Rep)> {
        if root {
            return None;
        }
        self.slot_read(stage)
    }
    fn store_capture(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _depth: u16,
        _slot: u16,
        value: ir::Value,
    ) -> Option<()> {
        self.slot_write(stage, value)
    }
    /// A frame local is the caller's frame slot (`Homes::local_load`), as an environment local is.
    fn load_local(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        _miss: Option<ir::Block>,
    ) -> Option<(ir::Value, Rep)> {
        if !self.plans.environment {
            return None;
        }
        self.homes.local_load(stage.builder, slot)
    }
    fn store_local(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        value: ir::Value,
        _miss: Option<ir::Block>,
    ) -> bool {
        self.plans.environment
            && self
                .homes
                .local_define(stage.builder, slot, value)
                .is_some()
    }
    /// A copy into a frame local keeps the register's every fact, a value the build holds whole included.
    fn copy_to_local(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        source: Register,
        _miss: Option<ir::Block>,
    ) -> Option<ir::Value> {
        if !self.plans.environment {
            return None;
        }
        self.homes.local_store(stage.builder, slot, source)
    }
}

impl<H: Homes> staged::GlobalFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    /// A name the caller proved unbound (`ClosedPlans::unbound`); any other is no fact here.
    fn global_binding(&mut self, _proof: EmitProof) -> staged::GlobalBinding {
        match self.plans.unbound {
            Some(_) => staged::GlobalBinding::Unbound,
            None => staged::GlobalBinding::Dynamic,
        }
    }
    /// The unbound name's ReferenceError is the record the caller built (`ClosedPlans::unbound`).
    fn global_unbound(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        _atom: u32,
    ) -> Option<()> {
        let error = self.plans.unbound?;
        self.homes
            .write(stage.builder, destination, error, Rep::Word);
        Some(())
    }
}
impl<H: Homes> staged::CallFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    const NATIVE_CALLEES: bool = false;
    const THIS_PATHS: bool = false;
    const METHOD_CALLEES: bool = false;
    /// A closed call has no VM to run it: the row's decoded site goes to the caller, which calls the
    /// closed function (or host edge) its facts name (`Stepped::Call`).
    fn call_helper(
        &mut self,
        stage: &mut Emit<'_, '_>,
        site: &staged::Invocation,
        _direct: Option<ir::Value>,
    ) -> Option<ir::Value> {
        if !self.plans.call {
            return None;
        }
        self.called = Some(*site);
        Some(stage.constant(0))
    }
}
/// The element of a planned read at an int32 key that is in its bounds or absent. A fixed literal's word is read at
/// the clamped `index` (0 where absent, so the load stays in the array) and selected; a growing array's is read in
/// the branch `present` takes, so its load runs only on the in-range path.
fn optional_element(
    stage: &mut Emit<'_, '_>,
    array: ir::Value,
    (element, index): (staged::sealed::Place, ir::Value),
    (present, absent): (ir::Value, Absent),
    through: Option<ir::Value>,
) -> ir::Value {
    let Some(values) = through else {
        let address = staged::sealed::element(stage, array, index);
        let word = staged::sealed::read_element(stage, address, element);
        let word = held_as_absent(stage, word, absent);
        let absent = absent.materialize(stage.builder);
        return stage.select(present, word, absent);
    };
    element_or_absent(stage, present, absent, |stage| {
        let address = staged::sealed::element(stage, values, index);
        let word = staged::sealed::read_element(stage, address, element);
        held_as_absent(stage, word, absent)
    })
}
/// An element `word` in the type of the hole `absent` it meets: an int32 element read as int32-or-absent is its
/// sign-extended word (`closed_code::ABSENT_INT32`'s encoding); any other element already has the hole's type.
fn held_as_absent(stage: &mut Emit<'_, '_>, word: ir::Value, absent: Absent) -> ir::Value {
    match (stage.builder.func.dfg.value_type(word), absent.ty()) {
        (ir::types::I32, ir::types::I64) => stage.builder.ins().sextend(ir::types::I64, word),
        _ => word,
    }
}
/// The word a planned read takes where `present` holds, else `absent`: one branch on `present`, the element loaded
/// on its own block and the hole built on another, the two words meeting at a parameter of the join.
fn element_or_absent(
    stage: &mut Emit<'_, '_>,
    present: ir::Value,
    absent: Absent,
    load: impl FnOnce(&mut Emit<'_, '_>) -> ir::Value,
) -> ir::Value {
    let (loaded, missing, join) = (
        stage.builder.create_block(),
        stage.builder.create_block(),
        stage.builder.create_block(),
    );
    let word = stage.builder.append_block_param(join, absent.ty());
    stage.branch_if(present, (loaded, &[]), (missing, &[]));
    stage.builder.switch_to_block(loaded);
    stage.builder.seal_block(loaded);
    let element = load(stage);
    stage.goto(join, &[element]);
    stage.builder.switch_to_block(missing);
    stage.builder.seal_block(missing);
    let hole = absent.materialize(stage.builder);
    stage.goto(join, &[hole]);
    stage.builder.switch_to_block(join);
    stage.builder.seal_block(join);
    word
}
impl<H: Homes> staged::ElementFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    /// An element of a closed array literal is where its plan says (`ClosedPlans::element_read`): no view, no guard.
    fn planned_element(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: Register,
        key: Operand,
    ) -> Option<ir::Value> {
        match self.plans.element_read? {
            ElementAt::Known(word, _) => Some(word),
            ElementAt::Sealed(place) => {
                let array = self.word(stage, base);
                Some(staged::sealed::read_element(stage, array, place))
            }
            ElementAt::Indexed(place) => {
                let array = self.word(stage, base);
                self.keyed_read(stage, array, key, place)
            }
            ElementAt::Offset { element, key, through } => {
                let array = match through {
                    Some(values) => values,
                    None => self.word(stage, base),
                };
                self.keyed_read(stage, array, Operand::register(key), element)
            }
            ElementAt::Stepped { step, element } => {
                let (index, Rep::Int32) = self.operand(stage, Operand::register(step.index))? else {
                    return None;
                };
                let address = staged::sealed::element_signed(stage, step.address, index);
                Some(staged::sealed::read_element(stage, address, element))
            }
            ElementAt::Optional {
                element,
                index,
                present,
                absent,
                through,
            } => {
                let array = self.word(stage, base);
                Some(optional_element(stage, array, (element, index), (present, absent), through))
            }
            ElementAt::Through { values, element } => self.keyed_read(stage, values, key, element),
        }
    }
    /// A store into a closed array literal is one write where its plan says (`ClosedPlans::element_store`): the
    /// key's fact bounds it into the literal, so no view, no bound test, no barrier (the arena holds no counts). A
    /// growing array's store past its length makes room first (`store_past_length`).
    fn planned_element_store(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: Register,
        key: Register,
        value: Register,
    ) -> Option<ir::Value> {
        let store = self.plans.element_store?;
        let array = self.word(stage, base);
        let (word, rep) = self.operand(stage, Operand::register(value))?;
        let word = match (rep, store.place.held) {
            // An int32-or-absent value in a binary64 element is the Number it reads as.
            (Rep::Optional, staged::sealed::Held::Float64) => closed_code::optional_as_number(stage.builder, word),
            _ if store.widen => widened(stage, word, store.place.held),
            _ => word,
        };
        if let Some(step) = store.step {
            return self.stepped_store(stage, step, store.place, word);
        }
        match store.grow {
            Some(grow) => store_past_length(stage, self.homes, grow, store.place, word),
            None => {
                let (index, Rep::Int32) = self.operand(stage, Operand::register(key))? else {
                    return None;
                };
                let elements = match store.through {
                    Some(register) => self.homes.grown_values(stage.builder, register),
                    None => array,
                };
                write_element(stage, elements, index, store.place, word);
            }
        }
        Some(word)
    }
}
impl<H: Homes> staged::PropertyFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    type Plans = ClosedPlans;
    fn plans(&self) -> ClosedPlans {
        self.plans
    }
    /// A closed function's `this` is bound by its Static fact: no test.
    fn field_this(&mut self, stage: &mut Emit<'_, '_>, _miss: ir::Block) -> Option<ir::Value> {
        self.homes.this(stage.builder)
    }
    /// A read whose value the caller already holds (`FieldAt::Known`) answers before the row reads its base,
    /// which may hold no word (a host object the build knows).
    fn hoisted(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _lookup: quench_runtime::bytecode::FieldLookup,
    ) -> Option<ir::Value> {
        match self.plans.field? {
            FieldAt::Known(_) => self.known_value(stage, staged::property::Owner::Temporary),
            FieldAt::Sealed(_) => None,
        }
    }
    fn known_value(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _owner: staged::property::Owner,
    ) -> Option<ir::Value> {
        match self.plans.field? {
            FieldAt::Known(Some((word, _))) => Some(word),
            FieldAt::Known(None) => Some(stage.constant(0)),
            FieldAt::Sealed(_) => None,
        }
    }
    /// A local base (a local read fused into the lookup) is the address the caller's frame slot holds.
    fn local_base(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        _miss: ir::Block,
    ) -> Option<ir::Value> {
        match self.homes.local_load(stage.builder, slot)? {
            (word, Rep::Word) => Some(word),
            _ => None,
        }
    }
    /// A binary64 place takes the Number word of an int32 or binary64 register.
    fn stored_number(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        miss: ir::Block,
    ) -> Option<ir::Value> {
        use staged::NumericFrame as _;
        Some(
            self.number_operand(stage, Operand::register(register), miss)?
                .word(),
        )
    }
}

impl<H: Homes> staged::NumericFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    /// An int32 register as itself; an int32-or-absent word (`closed_code::ABSENT_INT32`) as its low half, with the
    /// test that it is present.
    fn optional_int(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
    ) -> Option<(ir::Value, Option<ir::Value>)> {
        match self.operand(stage, operand)? {
            (word, Rep::Int32) => Some((word, None)),
            (word, Rep::Optional) => {
                let present = closed_code::optional_present(stage.builder, word);
                Some((stage.builder.ins().ireduce(ir::types::I32, word), Some(present)))
            }
            _ => None,
        }
    }

    /// Two direct objects or `null`s by their types (`object_or_null`): their words compare by identity.
    fn identity_typed(&mut self, _stage: &mut Emit<'_, '_>, operands: [Operand; 2]) -> bool {
        operands
            .into_iter()
            .all(|operand| self.object_or_null(operand))
    }
    /// Two numbers compare in int32 where both are, else in binary64; two addresses (or `null`) or two
    /// booleans by their words: all by the operands' Static representations.
    fn static_operands(
        &mut self,
        stage: &mut Emit<'_, '_>,
        [left, right]: [Operand; 2],
    ) -> Option<staged::compare::PairFact> {
        use staged::compare::PairFact;
        let (Some((_, left)), Some((_, right))) =
            (self.operand(stage, left), self.operand(stage, right))
        else {
            return None;
        };
        let numbers = [left, right].iter().all(|rep| matches!(rep, Rep::Int32 | Rep::Float64 | Rep::Optional));
        if numbers && self.plans.absence == Absence::Equal {
            return Some(PairFact::Absent);
        }
        match (left, right) {
            (Rep::Int32, Rep::Int32) => Some(PairFact::Number(staged::Domain::Int32)),
            (Rep::Int32 | Rep::Float64 | Rep::Optional, Rep::Int32 | Rep::Float64 | Rep::Optional) => {
                Some(PairFact::Number(staged::Domain::Float64))
            }
            (Rep::Word, Rep::Word) | (Rep::Byte, Rep::Byte) => Some(PairFact::Identity),
            _ => None,
        }
    }
    /// Two numbers that may be absent, each as the binary64 that keeps `null` apart (`closed_code::absent_equal`).
    fn absent_equal(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operands: [Operand; 2],
        strict: bool,
    ) -> Option<ir::Value> {
        let mut number = |operand| {
            Some(match self.operand(stage, operand)? {
                (word, Rep::Int32) => stage.i32_to_f64(word),
                (word, Rep::Float64) => word,
                (word, Rep::Optional) => closed_code::optional_as_number(stage.builder, word),
                _ => return None,
            })
        };
        let (left, right) = (number(operands[0])?, number(operands[1])?);
        Some(closed_code::absent_equal(stage.builder, [left, right], strict))
    }
    /// An int32 operand by its Static fact; a binary64 one is no int32 by its fact, and the row that
    /// asks for one leaves (the caller's facts named the wrong domain).
    fn int_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Int32<ir::Value>> {
        if self.plans.float {
            return None;
        }
        match self.operand(stage, operand)? {
            (word, Rep::Int32) => Some(Int32::by_fact(word, IntFact::int32_home())),
            _ => None,
        }
    }
    /// ToInt32 of an operand by its Static fact: an int32 as itself, a binary64 by the total conversion
    /// (`staged::int32::int32_of_double`), which leaves nowhere.
    fn int32_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Int32<ir::Value>> {
        let word = match self.operand(stage, operand)? {
            (word, Rep::Int32) => word,
            (word, Rep::Float64) if self.plans.truncated => {
                quench_runtime::staged::int32::truncated_int32(stage, word)
            }
            (word, Rep::Float64) => quench_runtime::staged::int32::int32_of_double(stage, word),
            // ToInt32 of `undefined` and `null` is 0, the low half of their word (`closed_code::ABSENT_INT32`).
            (word, Rep::Optional) => stage.builder.ins().ireduce(ir::types::I32, word),
            _ => return None,
        };
        Some(Int32::by_fact(word, IntFact::int32_home()))
    }
    /// A Number operand by its Static fact: a binary64 as itself, an int32 widened exactly.
    fn number_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Float64<ir::Value>> {
        let word = match self.operand(stage, operand)? {
            (word, Rep::Int32) => stage.i32_to_f64(word),
            (word, Rep::Float64) if self.plans.absence == Absence::NullZero => {
                closed_code::null_as_zero(stage.builder, word)
            }
            (word, Rep::Float64) => word,
            (word, Rep::Optional) if self.plans.absence == Absence::NullZero => {
                closed_code::optional_null_zero(stage.builder, word)
            }
            (word, Rep::Optional) => closed_code::optional_number(stage.builder, word),
            _ => return None,
        };
        Some(Float64::by_fact(word, NumberFact::float64_home()))
    }
    fn prove_number(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        _register: Register,
        _miss: ir::Block,
    ) -> Option<()> {
        Some(())
    }
    fn held_int(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<Int32<ir::Value>> {
        let (word, rep) = self.operand(stage, operand)?;
        (rep == Rep::Int32).then(|| Int32::by_fact(word, IntFact::int32_home()))
    }
    fn miss(&self) -> ir::Block {
        self.miss
    }
    fn number_by_facts(&self, decoded: NumberOperation) -> NumberOperation {
        self.plans.number.unwrap_or(decoded)
    }
    /// The general operator is the edge's value the plan holds (`ClosedPlans::host`).
    fn general_operators(&self) -> bool {
        self.plans.host.is_some()
    }
    /// An operand's word is the word its representation holds (a register's or a constant's).
    fn operand_word(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<ir::Value> {
        self.operand(stage, operand).map(|(word, _)| word)
    }
    fn int_fact(&self) -> Rep {
        Rep::Int32
    }
    fn number_fact(&self) -> Rep {
        Rep::Float64
    }
}

/// `operation` emitted into `builder` by its staged Number row (`staged::numeric::step`) over the caller's
/// `homes`, its word (a relation's condition, which defines no register): `Err(Residue)` where the row left or emitted a guard the facts did not decide, which the caller
/// must not keep (it declines the function, whose builder then holds a jump to a miss with no code).
pub fn number(
    builder: &mut FunctionBuilder<'_>,
    homes: &mut impl Homes,
    operation: NumberOperation,
) -> Result<ir::Value, Residue> {
    let (miss, since) = miss_block(builder);
    let mut stage = Emit {
        builder: &mut *builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    let mut frame = ClosedFrame {
        homes,
        miss,
        residue: false,
        plans: ClosedPlans::default(),
        called: None,
        context: DecodeContext::EMPTY,
    };
    let step = staged::numeric::step_of::<{ staged::numeric::kind::ANY }, _, _>(
        &mut stage, &mut frame, operation,
    );
    let residue = frame.residue;
    match step {
        staged::Step::Value(word) if !residue && !has_predecessor(builder, (miss, since)) => Ok(word),
        _ => Err(Residue),
    }
}

/// An int32 `value` as a place of `held` keeps it where the place is wider: a binary64 place its Number, a word place
/// (an int32-or-absent's, `Rep::Optional`) its int32 sign-extended.
fn widened(stage: &mut Emit<'_, '_>, value: ir::Value, held: staged::sealed::Held) -> ir::Value {
    match held {
        staged::sealed::Held::Word => closed_code::sign_extended(stage.builder, value),
        _ => stage.i32_to_f64(value),
    }
}

/// `word` in the representation `rep` names: a boolean a field's byte load widened to a word is its byte again
/// (the condition a comparison defines, `Rep::Byte`).
fn byte_of(builder: &mut FunctionBuilder<'_>, word: ir::Value, rep: Rep) -> ir::Value {
    if rep == Rep::Byte && builder.func.dfg.value_type(word) != ir::types::I8 {
        return builder
            .ins()
            .icmp_imm_u(ir::condcodes::IntCC::NotEqual, word, 0);
    }
    word
}

/// The representation a sealed word is held in.
fn held_rep(held: staged::sealed::Held) -> Rep {
    match held {
        staged::sealed::Held::Int32 => Rep::Int32,
        staged::sealed::Held::Float64 => Rep::Float64,
        staged::sealed::Held::Word => Rep::Word,
        staged::sealed::Held::Byte => Rep::Byte,
    }
}

/// What a register or flow step did: defined its registers, ended in control the caller realizes, or
/// decoded a call site the caller realizes (its callee is a closed function or host edge of its facts).
#[derive(Debug, Clone, Copy)]
pub enum Stepped {
    Value,
    Control(Flow),
    Call(staged::Invocation),
}

/// `instruction` emitted into `builder` by its staged row (`staged::step`, decoded by `Operation::decode`
/// over `context`) over the caller's `homes` and the instruction's property `plans`, where its row family
/// is one this frame answers whole (`Decoder::Flow`: moves, constants, jumps, returns; `Decoder::Property`
/// with a plan: sealed fields): `Ok(None)` for any other instruction (no code emitted), `Err(Residue)` where
/// the row read a register no word holds, reached the miss, or left the step unresolved. A field read
/// defines the instruction's result register with the word its plan names.
pub fn step(
    builder: &mut FunctionBuilder<'_>,
    homes: &mut impl Homes,
    plans: ClosedPlans,
    instruction: WideInstruction,
    context: DecodeContext<'_>,
) -> Result<Option<Stepped>, Residue> {
    use quench_runtime::bytecode::Decoder;
    let admitted = match instruction.op().staged() {
        Some(Decoder::Flow) => true,
        Some(Decoder::Property) => plans.field.is_some() || plans.store.is_some(),
        Some(Decoder::Call) => plans.call,
        Some(Decoder::Generic) => plans.generic || plans.number.is_some(),
        Some(Decoder::Value) => {
            plans.number.is_some()
                || plans.this
                || plans.slot.is_some()
                || plans.host.is_some()
                || plans.generic
        }
        Some(Decoder::Names | Decoder::Local) => {
            plans.environment || plans.store.is_some() || plans.slot.is_some() || plans.cleanup
        }
        Some(Decoder::Proved) => plans.unbound.is_some(),
        Some(Decoder::WasmJump) => plans.table,
        Some(Decoder::Literal) => plans.allocated.is_some() || plans.element_write.is_some(),
        Some(Decoder::Element) => plans.element_read.is_some() || plans.element_store.is_some(),
        _ => false,
    };
    if !admitted {
        return Ok(None);
    }
    let (miss, since) = miss_block(builder);
    let decoded = match instruction.op().staged() {
        // A literal decodes under its allocation's proof, whose miss is the frame's.
        Some(Decoder::Literal) => staged::Operation::<ir::Value, EmitProof>::decode_literal(
            instruction,
            EmitProof::Allocation,
        ),
        // A name read decodes under its binding's proof: a name the caller proved unbound (`ClosedPlans::unbound`).
        Some(Decoder::Proved) => staged::Operation::<ir::Value, EmitProof>::decode_load_name(
            instruction,
            EmitProof::GlobalRead,
        ),
        _ => staged::Operation::<ir::Value, EmitProof>::decode(instruction, context),
    };
    let Some(operation) = decoded.map(|operation| {
        operation
            .initialized(plans.initialized)
            .defined(&plans)
            .decided(plans.truth)
            .resumed(plans.resumes)
    }) else {
        return Ok(None);
    };
    let mut stage = Emit {
        builder: &mut *builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    let mut frame = ClosedFrame {
        homes,
        miss,
        residue: false,
        plans,
        called: None,
        context,
    };
    let step = staged::step(&mut stage, &mut frame, operation);
    if frame.residue || has_predecessor(builder, (miss, since)) {
        return Err(Residue);
    }
    if let Some(site) = frame.called {
        return Ok(Some(Stepped::Call(site)));
    }
    match step {
        staged::Step::Value(word) => {
            if let Some((word, rep)) = plans.defined(word) {
                let word = byte_of(builder, word, rep);
                homes.write(builder, instruction.result_register(), word, rep)
            }
            Ok(Some(Stepped::Value))
        }
        staged::Step::Control(flow) => Ok(Some(Stepped::Control(flow))),
        _ => Err(Residue),
    }
}

/// Branches to `taken` where `condition` holds, else to `on` (a `Flow::Branch` the caller realizes). A
/// condition that is a word's test for zero (`Stage::not`, a row's negation) branches on the word itself
/// with the targets swapped, so the code keeps the polarity of the word's own test.
// HAND-WRITTEN [emits machine code by hand]
// Why: builds the conditional branch by hand, testing for a zero comparison word before choosing the jump form.
// Delete by: the staged row's emit projection through compiled/emit_machine should emit the branch, so this zero test goes.
pub fn branch(
    builder: &mut FunctionBuilder<'_>,
    condition: ir::Value,
    taken: ir::Block,
    on: ir::Block,
) {
    if let Some(word) = zero_test(&builder.func.dfg, condition) {
        builder.ins().brif(word, on, &[], taken, &[]);
        return;
    }
    builder.ins().brif(condition, taken, &[], on, &[]);
}

/// Goes to `entries[index]`, or to the last entry for an index past them (a `Flow::Table` the caller realizes).
// HAND-WRITTEN [emits machine code by hand]
// Why: builds the jump table by hand from the blocks of the table's entries.
// Delete by: the staged row's emit projection through compiled/emit_machine should emit the table, as `branch`.
pub fn table(builder: &mut FunctionBuilder<'_>, index: ir::Value, entries: &[ir::Block]) {
    let Some((last, cases)) = entries.split_last() else {
        return;
    };
    let pool = &mut builder.func.dfg.value_lists;
    let default = ir::BlockCall::new(*last, [], pool);
    let cases: Vec<ir::BlockCall> = cases
        .iter()
        .map(|block| ir::BlockCall::new(*block, [], pool))
        .collect();
    let jump_table = builder.create_jump_table(ir::JumpTableData::new(default, &cases));
    builder.ins().br_table(index, jump_table);
}

/// The word `condition` tests for zero (`icmp eq word, 0`), if it is such a test.
fn zero_test(dfg: &ir::DataFlowGraph, condition: ir::Value) -> Option<ir::Value> {
    let ir::ValueDef::Result(inst, 0) = dfg.value_def(condition) else {
        return None;
    };
    let ir::InstructionData::IntCompare {
        cond: ir::condcodes::IntCC::Equal,
        args: [word, zero],
        ..
    } = dfg.insts[inst]
    else {
        return None;
    };
    let ir::ValueDef::Result(constant, 0) = dfg.value_def(zero) else {
        return None;
    };
    matches!(dfg.insts[constant], ir::InstructionData::UnaryImm { opcode: ir::Opcode::Iconst, imm } if imm.bits() == 0).then_some(word)
}

/// A block for a row's miss, and the count of instructions before it: only one emitted since can jump to it.
fn miss_block(builder: &mut FunctionBuilder<'_>) -> (ir::Block, usize) {
    (builder.create_block(), builder.func.dfg.num_insts())
}

/// Whether an instruction emitted since the miss `block` was made jumps to it (`miss_block`).
fn has_predecessor(builder: &FunctionBuilder<'_>, (block, since): (ir::Block, usize)) -> bool {
    let func = &builder.func;
    (since..func.dfg.num_insts()).map(<ir::Inst as cranelift_codegen::entity::EntityRef>::new).any(|inst| {
        func.layout.inst_block(inst).is_some()
            && func.dfg.insts[inst]
                .branch_destination(&func.dfg.jump_tables, &func.dfg.exception_tables)
                .iter()
                .any(|call| call.block(&func.dfg.value_lists) == block)
    })
}

/// The Emit stage over `builder` for a row that needs no frame: a sealed record's place, read or written.
fn stage<'a, 'b>(builder: &'a mut FunctionBuilder<'b>) -> Emit<'a, 'b> {
    Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    }
}

/// The field at `place` of the sealed record `record` (`staged::sealed::read`).
pub fn field_read(
    builder: &mut FunctionBuilder<'_>,
    record: ir::Value,
    place: staged::sealed::Place,
) -> ir::Value {
    staged::sealed::read(&mut stage(builder), record, place)
}

/// Writes `value` to the field at `place` of the sealed record `record` (`staged::sealed::write`).
pub fn field_write(
    builder: &mut FunctionBuilder<'_>,
    record: ir::Value,
    place: staged::sealed::Place,
    value: ir::Value,
) {
    staged::sealed::write(&mut stage(builder), record, place, value)
}

/// The wide code unit at the non-negative int32 `index` of the units at `units` (`staged::code_units::wide_unit`).
pub fn wide_unit(
    builder: &mut FunctionBuilder<'_>,
    units: ir::Value,
    index: ir::Value,
) -> ir::Value {
    staged::code_units::wide_unit(&mut stage(builder), units, index)
}

/// The binary64 of the wide unit at the int32 `index` of the `count` units at `units`, NaN outside them
/// (`staged::code_units::unit_or_nan`).
pub fn unit_or_nan(builder: &mut FunctionBuilder<'_>, units: ir::Value, index: ir::Value, count: i64) -> ir::Value {
    staged::code_units::unit_or_nan(&mut stage(builder), units, index, count)
}

/// The bytes of an ASCII string past its first `start` (`staged::code_units::suffix`).
pub fn suffix(builder: &mut FunctionBuilder<'_>, string: (ir::Value, ir::Value), start: i64) -> (ir::Value, ir::Value) {
    staged::code_units::suffix(&mut stage(builder), string, start)
}

/// The address of record `index` of `count` records of `1 << shift` bytes from `records`, `outside` where `index` lies
/// outside them (`staged::code_units::record_or`).
pub fn record_or(
    builder: &mut FunctionBuilder<'_>,
    records: ir::Value,
    index: ir::Value,
    layout: (i64, i64),
    outside: ir::Value,
) -> ir::Value {
    staged::code_units::record_or(&mut stage(builder), records, index, layout, outside)
}

/// The element at `place` past `address` (`staged::sealed::read_element`).
pub fn element_read(
    builder: &mut FunctionBuilder<'_>,
    address: ir::Value,
    place: staged::sealed::Place,
) -> ir::Value {
    staged::sealed::read_element(&mut stage(builder), address, place)
}

/// Writes `value` to the element at `place` past `address` (`staged::sealed::write_element`).
pub fn element_write(
    builder: &mut FunctionBuilder<'_>,
    address: ir::Value,
    place: staged::sealed::Place,
    value: ir::Value,
) {
    staged::sealed::write_element(&mut stage(builder), address, place, value)
}

/// The address of the word at the non-negative int32 `index` of the words at `base` (`staged::sealed::element`).
pub fn element(builder: &mut FunctionBuilder<'_>, base: ir::Value, index: ir::Value) -> ir::Value {
    staged::sealed::element(&mut stage(builder), base, index)
}
