//! The closed-world projection (AOT, `Division::Frozen`): the staged rows on the `Emit` stage over a
//! frame whose register facts are the closed program's Static facts. A tier names the operation and
//! its facts (`staged::numeric::binary_operation` decides what an operator means, the facts pick its
//! domain and overflow mode); the row is the meaning, emitted (Futamura's first projection). The
//! frame keeps its registers where the caller does (`Homes`), each in the representation its fact
//! names, and answers every operand from its fact with no guard (rule 1, fact elimination). A guard
//! a row still emits jumps to the frame's miss block, and a projection with a reachable miss is no
//! Jones-optimal residual: it is refused, so the caller keeps nothing a Static fact decides.

#[allow(unused_imports)]
use crate::ext_traits::*;
use super::*;
use crate::compiled::object_slots::Emit;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::NumericStage as _;
use quench_runtime::staged::{self as staged, Domain, Edge, Float64, Int32, IntFact, NumberFact, NumberOperation};

/// Where the caller keeps a closed function's registers and constants: each a value of the
/// representation its fact names (an int32 as `i32`, a binary64 as `f64`).
pub trait Homes {
    /// `operand`'s value and representation (a register's, or a constant's), `None` where its fact names no Number.
    fn read(&mut self, builder: &mut FunctionBuilder<'_>, operand: Operand) -> Option<(ir::Value, Domain)>;
    /// Defines `register` as `value` of representation `domain`.
    fn write(&mut self, builder: &mut FunctionBuilder<'_>, register: Register, value: ir::Value, domain: Domain);
}

/// A guard a row emitted on a Static fact: the projection leaves residue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Residue;

/// The register frame of a closed function (`staged::Frame` over `Emit`): its registers the caller's
/// homes, its facts their representations, Static.
struct ClosedFrame<'h, H: Homes> {
    homes: &'h mut H,
    miss: ir::Block,
}

impl<H: Homes> ClosedFrame<'_, H> {
    fn operand(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<(ir::Value, Domain)> {
        self.homes.read(stage.builder, operand)
    }
}

impl<H: Homes> staged::Frame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    type Fact = Domain;
    type Control = Edge;

    fn fact(&self, _register: Register) -> Domain { Domain::Int32 }
    fn read(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        self.operand(stage, Operand::register(register)).expect("a Number row reads a Number register").0
    }
    fn write(&mut self, stage: &mut Emit<'_, '_>, register: Register, word: ir::Value, fact: Domain) {
        self.homes.write(stage.builder, register, word, fact);
    }
    fn this(&mut self, _stage: &mut Emit<'_, '_>) -> ir::Value { unreachable!("a Number row reads no this") }
    fn define_this(&mut self, _stage: &mut Emit<'_, '_>, _destination: Register, _this: ir::Value) { unreachable!("a Number row reads no this") }
    fn constant(&mut self, _stage: &mut Emit<'_, '_>, _constant: staged::Constant) -> (ir::Value, Domain) {
        unreachable!("a Number row reads its constants through its operands")
    }
    fn truthiness(&mut self, _stage: &mut Emit<'_, '_>, _register: Register) -> Option<ir::Value> { None }
    fn branch(&mut self, _stage: &mut Emit<'_, '_>, _condition: ir::Value) -> Edge { unreachable!("a value row branches nowhere") }
    fn jump(&mut self, _stage: &mut Emit<'_, '_>) -> Edge { unreachable!("a value row jumps nowhere") }
    fn boolean(&mut self, _stage: &mut Emit<'_, '_>, condition: ir::Value) -> (ir::Value, Domain) { (condition, Domain::Int32) }
}

impl<H: Homes> staged::GlobalFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {}
impl<H: Homes> staged::CallFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {}
impl<H: Homes> staged::ElementFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {}
impl<H: Homes> staged::PropertyFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    type Plans = staged::NoPlans;
    fn plans(&self) -> staged::NoPlans { staged::NoPlans }
}

impl<H: Homes> staged::NumericFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    /// An int32 operand by its Static fact; a binary64 one is no int32 by its fact, and the row that
    /// asks for one leaves (the caller's facts named the wrong domain).
    fn int_operand(&mut self, stage: &mut Emit<'_, '_>, operand: Operand, _miss: ir::Block) -> Option<Int32<ir::Value>> {
        match self.operand(stage, operand)? {
            (word, Domain::Int32) => Some(Int32::by_fact(word, IntFact::int32_home())),
            (_, Domain::Float64) => None,
        }
    }
    /// A Number operand by its Static fact: a binary64 as itself, an int32 widened exactly.
    fn number_operand(&mut self, stage: &mut Emit<'_, '_>, operand: Operand, _miss: ir::Block) -> Option<Float64<ir::Value>> {
        let word = match self.operand(stage, operand)? {
            (word, Domain::Int32) => stage.i32_to_f64(word),
            (word, Domain::Float64) => word,
        };
        Some(Float64::by_fact(word, NumberFact::float64_home()))
    }
    fn prove_number(&mut self, _stage: &mut Emit<'_, '_>, _register: Register, _miss: ir::Block) -> Option<()> { Some(()) }
    fn held_int(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<Int32<ir::Value>> {
        let (word, domain) = self.operand(stage, operand)?;
        (domain == Domain::Int32).then(|| Int32::by_fact(word, IntFact::int32_home()))
    }
    fn miss(&self) -> ir::Block { self.miss }
    fn int_fact(&self) -> Domain { Domain::Int32 }
    fn number_fact(&self) -> Domain { Domain::Float64 }
}

/// `operation` emitted into `builder` by its staged Number row (`staged::numeric::step`) over the caller's
/// `homes`, its word (a relation's condition, which defines no register): `Err(Residue)` where the row left or emitted a guard the facts did not decide, which the caller
/// must not keep (it declines the function, whose builder then holds a jump to a miss with no code).
pub fn number(builder: &mut FunctionBuilder<'_>, homes: &mut impl Homes, operation: NumberOperation) -> Result<ir::Value, Residue> {
    let miss = builder.create_block();
    let mut stage = Emit { builder: &mut *builder, property_values: None, gate: None, payload: None };
    let mut frame = ClosedFrame { homes, miss };
    let step = staged::numeric::step_of::<{ staged::numeric::kind::ANY }, _, _>(&mut stage, &mut frame, operation);
    match step {
        staged::Step::Value(word) if !has_predecessor(builder, miss) => Ok(word),
        _ => Err(Residue),
    }
}

/// Whether any instruction jumps to `block`.
fn has_predecessor(builder: &FunctionBuilder<'_>, block: ir::Block) -> bool {
    builder.func.layout.blocks().any(|from| builder.func.layout.block_insts(from).any(|inst| {
        builder.func.dfg.insts[inst].branch_destination(&builder.func.dfg.jump_tables, &builder.func.dfg.exception_tables)
            .iter().any(|call| call.block(&builder.func.dfg.value_lists) == block)
    }))
}

/// The Emit stage over `builder` for a row that needs no frame: a sealed record's place, read or written.
fn stage<'a, 'b>(builder: &'a mut FunctionBuilder<'b>) -> Emit<'a, 'b> {
    Emit { builder, property_values: None, gate: None, payload: None }
}

/// The field at `place` of the sealed record `record` (`staged::sealed::read`).
pub fn field_read(builder: &mut FunctionBuilder<'_>, record: ir::Value, place: staged::sealed::Place) -> ir::Value {
    staged::sealed::read(&mut stage(builder), record, place)
}

/// Writes `value` to the field at `place` of the sealed record `record` (`staged::sealed::write`).
pub fn field_write(builder: &mut FunctionBuilder<'_>, record: ir::Value, place: staged::sealed::Place, value: ir::Value) {
    staged::sealed::write(&mut stage(builder), record, place, value)
}

/// The address of the word at the non-negative int32 `index` of the words at `base` (`staged::sealed::element`).
pub fn element(builder: &mut FunctionBuilder<'_>, base: ir::Value, index: ir::Value) -> ir::Value {
    staged::sealed::element(&mut stage(builder), base, index)
}
