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

use quench_runtime::bytecode::{Operand, Register, WideInstruction};
use quench_runtime::staged::DecodeContext;
use quench_runtime::staged::proofs::{Fit, RowFacts, Slot};
use quench_runtime::typed_ir::{IntRange, Reals, Type};
use quench_runtime::staged::NumericStage as _;
use quench_runtime::staged::{
    self as staged, Float64, Int32, NumberOperation,
};

mod edges;
pub use edges::EdgeEmitter;
mod element_grow;
pub use element_grow::ElementGrow;
use element_grow::grow_element;
mod elements;
mod views;
mod calls;
pub use calls::{Answer, Argument, CallEmitter, CallPlan, Callee, DirectCall, Emitters, Made, Receiving, SolvedTarget};
mod direct;
mod frame;
mod text;
pub use text::text_word;
mod frame_rows;
mod locals;
pub use locals::Locals;
mod numeric;
mod plans;
mod representation;
pub use representation::{closure, convert, optional, payload};
mod global;
pub use global::Global;
mod storage;
pub use storage::{Storage, initial_word};
mod sealed;
mod step;

pub use numeric::number;
pub use plans::{
    Absence, Absent, AllocatedRecord, CellWrite, ClosedPlans, ClosedProofs, ElementAt, ElementStore, ElementWrite, ErrorMessagePlan,
    FieldAt, MessageWrite, SlotAt, StepAt, StoreAt, StoredTicket,
};
pub use sealed::{
    cell_bump, cell_next, element, element_read, element_write, field_read, field_write, record_or,
    suffix, unit_or_nan, wide_unit,
};
pub use step::{Stepped, step};

/// The representation a closed register holds its value in, which its Static fact names: an int32 as
/// `i32`, a binary64 as `f64`, an int32 or `undefined`/`null` as a word (`Optional`: the int32 sign-extended, absent
/// `ValueLayout::ABSENT_INT32`), a binary64 or `undefined` as an `f64` (`MaybeNumber`: `undefined` as the bits
/// `ValueLayout::UNDEFINED_NUMBER`, which a read as a Number turns into NaN), an object's address (or 0 for `null`) as
/// a word, a boolean as a byte; a value the build knows, or one no single word holds, is no register word at all
/// (`Static`).
///
/// The closed layer's representation is the solver's `ClosedRep`, the open depths' `Rep` extended with the closed-only
/// words. Its words (`ClosedRep::encode`, `ClosedRep::decode`) are defined beside the runtime `Value`.
pub use quench_runtime::staged::proofs::ClosedRep as Rep;

/// Where the caller keeps a closed function's registers and constants: each a value of the
/// representation its fact names.
pub trait Homes {
    /// The decided facts of the row being defined, when the caller has them (`RowFacts`, sealed by the solve).
    fn row(&self) -> Option<&RowFacts<'_>> {
        None
    }

    /// Resolve a string constant's text id to its data address when materializing a word. The caller's
    /// set names the text, so the id is never an index into one file's pool.
    fn string_address(
        &self,
        _builder: &mut Builder<'_>,
        _text: quench_facts::ids::TextId,
    ) -> Option<ir::Value> {
        None
    }

    /// The content comparison of two text addresses. An absent operand
    /// has no contents and compares false here.
    fn text_contents_equal(
        &self,
        _builder: &mut Builder<'_>,
        _words: [ir::Value; 2],
    ) -> Option<ir::Value> {
        None
    }

    /// Whether every use of this operand's home has an int32 representation.
    fn int32_home(&self, _operand: Operand) -> bool {
        false
    }

    /// The representation `register` holds before the step.
    fn fact(&self, register: Register) -> Rep;
    /// The type `register`'s value is proven to have where its representation does not name it (an object's
    /// address, a string the build holds whole), `None` where nothing finer than the representation is known.
    fn proven_type(&self, register: Register) -> Option<quench_runtime::typed_ir::Type> {
        self.row()?.proven_type(register)
    }
    /// `operand`'s value and representation (a register's, or a constant's), `None` where no word holds it.
    fn read(
        &mut self,
        builder: &mut Builder<'_>,
        operand: Operand,
    ) -> Option<(ir::Value, Rep)>;
    /// Defines `register` as `value` of representation `rep`.
    fn write(
        &mut self,
        builder: &mut Builder<'_>,
        register: Register,
        value: ir::Value,
        rep: Rep,
    );
    /// Defines `destination` as whatever `source` holds, in every word it takes: the word copied, `None`
    /// where it is no single word.
    fn copy(
        &mut self,
        builder: &mut Builder<'_>,
        destination: Register,
        source: Register,
    ) -> Option<ir::Value>;
    /// How many registers the function has.
    fn register_count(&self) -> usize;
    /// What the facts know of `register` before the step, as the product stage's facts half reads it
    /// (`staged::guided::GuidedFrame`): by default what its representation and proven type name.
    fn slot(&self, register: Register) -> Slot {
        match self.row() {
            Some(row) => row.guided(register, self.fit(register)),
            None => rep_slot(self.fact(register), self.proven_type(register)),
        }
    }
    /// The home class `register`'s slot is read as (`RowFacts::guided`): by its representation.
    fn fit(&self, register: Register) -> Fit {
        fit_of(self.fact(register))
    }
    /// The tested argument and its representation before the call. Refuse a guard without evidence for its word.
    fn checked_argument(&self, _arguments: quench_runtime::staged::Arguments, _index: u16) -> Option<(Register, Rep)> {
        None
    }
    /// The registers a call's arguments name, in order, where the caller holds the program's call records (a list's
    /// registers are the records'); `None` where it holds none.
    fn call_registers(&self, _arguments: quench_runtime::staged::Arguments) -> Option<Vec<Register>> {
        None
    }
    /// Whether `register` holds a string the row's facts prove is a text (`Proofs::text_at`).
    fn text_held(&self, _register: Register) -> bool {
        false
    }
    /// The function's `this`, an object's address, where it has one (a Static fact: no bound test).
    fn this(&mut self, _builder: &mut Builder<'_>) -> Option<ir::Value> {
        None
    }
    /// Storage for plain slots with no observable frame address.
    fn locals(&mut self) -> Option<&mut Locals> {
        None
    }
    /// Environment local `slot`, which the caller keeps in a frame slot (a closed function's environment,
    /// scalar-replaced): its word and representation (`Rep::Static` and no meaningful word for a value the
    /// build holds whole), `None` where it keeps no such slot.
    fn local_load(
        &mut self,
        builder: &mut Builder<'_>,
        slot: u16,
    ) -> Option<(ir::Value, Rep)> {
        self.locals()?.load(builder, slot)
    }
    /// Copies register `source` into local `slot`'s frame slot, with every fact it carries: the word copied
    /// (no meaningful word for a value the build holds whole).
    fn local_store(
        &mut self,
        builder: &mut Builder<'_>,
        slot: u16,
        source: Register,
    ) -> Option<ir::Value> {
        let value = self.read(builder, Operand::register(source))?;
        self.locals()?.store(builder, slot, value)
    }
    /// Defines local `slot`'s frame slot as `value`, in the representation the slot's fact after the step
    /// names (nothing for a slot that holds no word, as one in its temporal dead zone).
    fn local_define(
        &mut self,
        _builder: &mut Builder<'_>,
        _slot: u16,
        _value: ir::Value,
    ) -> Option<()> {
        None
    }
    /// Calls the growth edge of a growing array's store past its length (`ElementGrow`), which makes room for the key
    /// and stores `word` (the element's 64-bit word) there; the headers the call may have moved are reloaded.
    fn grow(&mut self, builder: &mut Builder<'_>, grow: ElementGrow, word: ir::Value);
    /// The values word of the growing array in `register`, read where the store writes (after any `grow`).
    fn grown_values(&mut self, builder: &mut Builder<'_>, register: Register) -> ir::Value;
}

/// The slot a register of representation `rep` and proven type `proven` has: any int32, any Number,
/// or a word of that type.
pub fn rep_slot(rep: Rep, proven: Option<Type>) -> Slot {
    match rep {
        Rep::Int32 => Slot::of_ints(IntRange::FULL),
        Rep::Float64 => Slot::of_reals(Reals::ANY),
        _ => Slot::of_type(proven.unwrap_or(Type::ANY)),
    }
}

/// The home class of a register of representation `rep`, which its slot is read as (`RowFacts::guided`).
pub fn fit_of(rep: Rep) -> Fit {
    match rep {
        Rep::Int32 => Fit::Int32,
        Rep::Float64 => Fit::Float64,
        _ => Fit::Other,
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

/// A pooled operand and a LoadConst result have the same machine encoding.
pub fn immediate(builder: &mut Builder<'_>, value: quench_runtime::Value) -> Option<(ir::Value, Rep)> {
    use closed_code::{constant, number};
    use ir::types;
    if let Some(int) = value.as_int() {
        return Some((constant(builder, types::I32, i64::from(int)), Rep::Int32));
    }
    if let Some(real) = value.as_number() {
        return Some((number(builder, real), Rep::Float64));
    }
    if let Some(word) = Rep::Byte.encode(value.to_bits()) {
        return Some((constant(builder, types::I8, word as i64), Rep::Byte));
    }
    use staged::closed_numbers::Absent;
    let absent = match value {
        _ if value.is_null() => Absent::Null,
        _ if value.is_undefined() => Absent::Undefined,
        _ => return None,
    };
    Some((closed_code::absent(builder, absent), Rep::Word))
}

/// The truthiness of an operand's `(word, representation)`: a boolean's byte, a word's (an object's address, 0 for `null`)
/// and an int32's whether it is not 0; a binary64's whether it is neither 0 nor NaN (`number_machine::number_truthy`),
/// which a Number-or-undefined binary64 shares (`undefined`'s bits are a NaN); a value the build holds whole has no
/// word here.
fn truthy(stage: &mut Emit<'_, '_>, operand: (ir::Value, Rep)) -> Option<ir::Value> {
    match operand {
        (word, Rep::Byte) => Some(word),
        (word, Rep::Word | Rep::Int32) => Some(stage.ne_imm(word, 0u64)),
        // An absent int32's word has a low half of 0 (`ValueLayout::ABSENT_INT32`), so the low half decides.
        (word, Rep::Optional) => Some(staged::closed_numbers::optional_truthy(stage.machine(), word)),
        (number, Rep::Float64 | Rep::MaybeNumber) => Some(quench_runtime::staged::number_machine::number_truthy(
            stage, number,
        )),
        (_, Rep::Static) => None,
    }
}

/// The int32 word of an operand's `(word, representation)` by its fact: an int32 as itself, a binary64 by ToInt32 (the
/// truncation alone where `truncated`, else the total conversion), an int32-or-absent by its low half, a
/// Number-or-undefined binary64 as its Number's (`undefined`'s NaN converts to 0).
fn int32_word(
    stage: &mut Emit<'_, '_>,
    truncated: bool,
    operand: (ir::Value, Rep),
) -> Option<ir::Value> {
    Some(match operand {
        (word, Rep::Int32) => word,
        (word, Rep::Float64) if truncated => {
            quench_runtime::staged::int32::truncated_int32(stage.machine(), word)
        }
        (word, Rep::Float64) => quench_runtime::staged::int32::int32_of_double(stage.machine(), word),
        // ToInt32 of `undefined` and `null` is 0, the low half of their word (`ValueLayout::ABSENT_INT32`).
        (word, Rep::Optional) => staged::emitted_words::narrow(stage.machine(), word),
        (word, Rep::MaybeNumber) => {
            let number = closed_code::maybe_number(stage.builder, word);
            return int32_word(stage, truncated, (number, Rep::Float64));
        }
        _ => return None,
    })
}

/// An int32 register as itself; an int32-or-absent word (`ValueLayout::ABSENT_INT32`) as its low half, with the
/// test that it is present.
fn optional_int_of(
    stage: &mut Emit<'_, '_>,
    operand: (ir::Value, Rep),
) -> Option<(ir::Value, Option<ir::Value>)> {
    match operand {
        (word, Rep::Int32) => Some((word, None)),
        (word, Rep::Optional) => {
            let (int32, present) = staged::closed_numbers::optional_int(stage.machine(), word);
            Some((int32, Some(present)))
        }
        _ => None,
    }
}

/// An int32 `value` as a place of `held` keeps it where the place is wider: a binary64 place its Number, a word place
/// (an int32-or-absent's, `Rep::Optional`) its int32 sign-extended.
fn widened(stage: &mut Emit<'_, '_>, value: ir::Value, held: staged::sealed::Held) -> ir::Value {
    match held {
        staged::sealed::Held::Word | staged::sealed::Held::Optional => {
            staged::closed_numbers::sign_extended(stage.builder, value)
        }
        _ => stage.i32_to_f64(value),
    }
}

/// `word` in the representation `rep` names: a boolean a field's byte load widened to a word is its byte again
/// (the condition a comparison defines, `Rep::Byte`).
fn byte_of(builder: &mut Builder<'_>, word: ir::Value, rep: Rep) -> ir::Value {
    if rep == Rep::Byte && builder.func().dfg.value_type(word) != ir::types::I8 {
        return staged::closed_access::is_nonzero(builder, word);
    }
    word
}

/// The representation a sealed word is held in.
pub fn held_rep(held: staged::sealed::Held) -> Rep {
    match held {
        staged::sealed::Held::Int32 => Rep::Int32,
        staged::sealed::Held::Float64 => Rep::Float64,
        staged::sealed::Held::Word => Rep::Word,
        staged::sealed::Held::Optional => Rep::Optional,
        staged::sealed::Held::Byte => Rep::Byte,
    }
}

/// Branches to `taken` where `condition` holds, else to `on` (a `Flow::Branch` the caller realizes). A
/// condition that is a word's test for zero (`Stage::not`, a row's negation) branches on the word itself
/// with the targets swapped, so the code keeps the polarity of the word's own test.
pub fn branch(
    builder: &mut Builder<'_>,
    condition: ir::Value,
    taken: ir::Block,
    on: ir::Block,
) {
    if let Some(word) = zero_test(&builder.func().dfg, condition) {
        staged::emitted_words::branch_if(builder, word, (on, &[]), (taken, &[]));
        return;
    }
    staged::emitted_words::branch_if(builder, condition, (taken, &[]), (on, &[]));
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
fn miss_block(builder: &mut Builder<'_>) -> (ir::Block, Option<usize>) {
    (closed_code::cold_block(builder), Some(builder.func().dfg.num_insts()))
}

/// Whether an instruction emitted since the miss `block` was made jumps to it (`miss_block`). A miss
/// with no `since` (a caller's trap, whose predecessors the caller accounts for) has none.
fn has_predecessor(builder: &Builder<'_>, (block, since): (ir::Block, Option<usize>)) -> bool {
    let Some(since) = since else {
        return false;
    };
    let func = &builder.func();
    (since..func.dfg.num_insts())
        .map(<ir::Inst as cranelift_codegen::entity::EntityRef>::new)
        .any(|inst| {
            func.layout.inst_block(inst).is_some()
                && func.dfg.insts[inst]
                    .branch_destination(&func.dfg.jump_tables, &func.dfg.exception_tables)
                    .iter()
                    .any(|call| call.block(&func.dfg.value_lists) == block)
        })
}
