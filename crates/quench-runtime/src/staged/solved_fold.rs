//! The one fold over the reached rows of a closed program's solve: a catamorphism over the solved IR. A post-solve
//! analysis that reads each reached row is a `RowAlgebra`: `fold_forward` runs it over the rows in pc order, and
//! `fold_backward` over them in reverse pc order, swept to a fixpoint. The fold decodes each row's instruction once
//! (`Decoded`), with its call form, successors and the reads it names, and hands the algebra the row's facts (`RowAt`).
//! An algebra never decodes an instruction itself.

use super::numeric::binary_operation;
use super::{DecodeContext, NumberOperation, Operation, TruthRule};
use crate::bytecode::unfold::visit_reads;
use crate::bytecode::{
    ImmediateRole, Operand, Register, WideInstruction, instruction_successors,
};
use crate::staged::Invocation;
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_frame::{Effect, Snapshot};
use crate::staged::program_set::ProgramSet;
use smallvec::SmallVec;

/// The registers an instruction reads, as the fold decodes them.
pub type Reads = SmallVec<[Register; 2]>;

/// What the fold decodes of one reached row, once per fold. A `RowAt` borrows it.
#[derive(Clone)]
pub struct Decoded {
    /// The call the instruction makes; `None` where the instruction is no call.
    pub call: Option<Invocation>,
    /// The pcs control passes to from the row, within the body.
    pub next: SmallVec<[usize; 2]>,
    /// The register the instruction defines.
    pub defined: Option<Register>,
    /// The defined register of a returning instruction, which its caller observes whole.
    pub returned: Option<Register>,
    /// The register a coercive truth test (a branch or `!`) reads for its truthiness alone.
    pub tested: Option<Register>,
    /// The registers the instruction reads; `None` where they are unknown, so every register is read whole.
    pub reads: Option<Reads>,
    /// Whether `reads` are truncated to their low 32 bits: a bitwise operator's operands are.
    pub truncates: bool,
    /// The Number operation the instruction is, if it is one.
    pub number: Option<NumberOperation>,
}

impl Decoded {
    /// Decodes the instruction at `pc` of a body of `len` instructions, under `context`.
    pub fn of(pc: usize, instruction: WideInstruction, len: usize, context: DecodeContext<'_>) -> Self {
        let mut next = instruction_successors(pc, instruction);
        next.retain(|target| *target < len);
        let (reads, truncates) = reads(instruction);
        let defined = instruction.defined_register();
        Self {
            call: Invocation::of(instruction, context),
            next,
            defined,
            returned: defined.filter(|_| instruction.split_return().1),
            tested: tested(instruction, context),
            reads,
            truncates,
            number: Operation::number_of(instruction),
        }
    }
}

/// One reached row of a solved body, as the fold presents it to an algebra.
pub struct RowAt<'a> {
    /// The global function whose body the row belongs to (`Solved::source`).
    pub function: u32,
    /// The row's program counter.
    pub pc: usize,
    /// The instruction at `pc`, in fixed-width form (`Function::instructions`).
    pub instruction: WideInstruction,
    /// The facts before the instruction runs.
    pub before: &'a Snapshot,
    /// The effect the solve recorded for the row (`before.effect`).
    pub effect: Option<Effect>,
    /// What the fold decoded of the row (`Decoded`).
    pub decoded: &'a Decoded,
    /// The decode context of the row's function, for the constants its operands name.
    pub context: DecodeContext<'a>,
}

/// An analysis over the reached rows. `row` folds one row into the accumulator. A forward fold presents rows in pc order
/// within a body, and bodies in solve order; a backward fold presents them in reverse pc order and sweeps again while
/// `take_change` reports a change. The fold owns the decoding; an algebra reads only `RowAt`.
pub trait RowAlgebra {
    type Acc;
    fn row(&mut self, at: RowAt<'_>, acc: Self::Acc) -> Self::Acc;

    /// Whether the algebra changed its accumulator since the last call, so a backward fold sweeps again. Forward folds
    /// never ask.
    fn take_change(&mut self) -> bool {
        false
    }
}

/// Folds every reached row of every solved body into `acc`, with `algebra`.
pub fn fold_forward<A: RowAlgebra>(
    set: &ProgramSet<'_>,
    solved: &[Option<Solved>],
    algebra: &mut A,
    acc: A::Acc,
) -> A::Acc {
    solved
        .iter()
        .flatten()
        .fold(acc, |acc, body| fold_body(set, body, &mut *algebra, acc))
}

/// Folds the reached rows of one solved body into `acc`, with `algebra`. A row the solve did not reach is skipped.
pub fn fold_body<A: RowAlgebra>(set: &ProgramSet<'_>, body: &Solved, algebra: &mut A, acc: A::Acc) -> A::Acc {
    let context = set.context(body.source);
    let len = body.before.len();
    let rows = set.record(body.source).instructions().zip(&body.before).enumerate();
    rows.fold(acc, |acc, (pc, (instruction, row))| {
        let Some(before) = row else { return acc };
        let decoded = Decoded::of(pc, instruction, len, context);
        algebra.row(row_at(body, pc, instruction, before, &decoded, context), acc)
    })
}

/// Folds the reached rows of one solved body into `acc` in reverse pc order, sweeping again while `algebra` reports a
/// change (`RowAlgebra::take_change`). Each row is decoded once, before the first sweep.
pub fn fold_backward<A: RowAlgebra>(set: &ProgramSet<'_>, body: &Solved, algebra: &mut A, mut acc: A::Acc) -> A::Acc {
    let context = set.context(body.source);
    let code: Vec<WideInstruction> = set.record(body.source).instructions().collect();
    let len = code.len();
    let decoded: Vec<Option<Decoded>> = (0..len)
        .map(|pc| {
            body.before.get(pc)?.as_ref()?;
            Some(Decoded::of(pc, code[pc], len, context))
        })
        .collect();
    loop {
        for pc in (0..len).rev() {
            let (Some(row), Some(Some(before))) = (&decoded[pc], body.before.get(pc)) else { continue };
            acc = algebra.row(row_at(body, pc, code[pc], before, row, context), acc);
        }
        if !algebra.take_change() {
            return acc;
        }
    }
}

/// The `RowAt` of the reached row at `pc` of `body`.
fn row_at<'a>(
    body: &Solved,
    pc: usize,
    instruction: WideInstruction,
    before: &'a Snapshot,
    decoded: &'a Decoded,
    context: DecodeContext<'a>,
) -> RowAt<'a> {
    RowAt {
        function: body.source,
        pc,
        instruction,
        before,
        effect: before.effect,
        decoded,
        context,
    }
}

/// The reads of `instruction` and whether they truncate to their low 32 bits. Only a bitwise operation truncates
/// unconditionally. A reader whose registers the renamer cannot name observes the entire frame (`None`).
pub fn reads(instruction: WideInstruction) -> (Option<Reads>, bool) {
    if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
        let mut reads = Reads::new();
        let complete = visit_reads(instruction, &mut |register| reads.push(register));
        return (complete.then_some(reads), false);
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let operation = binary_operation(instruction.binary_operator(), instruction.result_register(), left, right);
    let registers = [left, right]
        .into_iter()
        .filter_map(Operand::register_index)
        .collect();
    (
        Some(registers),
        matches!(operation, Some(NumberOperation::Bitwise(_))),
    )
}

/// The register a coercive truth test (a branch or `!`) reads for its truthiness alone. A nullish-or-false test also
/// observes nullishness, so it is an ordinary whole read.
fn tested(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Register> {
    match Operation::<(), ()>::decode(instruction, context)? {
        Operation::JumpIf { register, truth: TruthRule::Coercive, .. } => Some(register),
        Operation::LogicalNot { source, truth: TruthRule::Coercive, .. } => Some(source),
        _ => None,
    }
}
