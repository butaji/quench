//! A register-only region. Its only dynamic exit is a failed proof.
//! The same block row takes concrete words or Emit block parameters.
use super::*;
use crate::Value;
use crate::compile::aot_facts::Blocks;
use crate::staged::registers::{Inputs, Registers};
use crate::staged::{AllocationFrame, NumericStage, Row as StagedRow, Stage, flow::FlowStage};
use crate::staged::{abstract_arith, abstract_frame::Snapshot, compare::PairFact};
use std::ops::ControlFlow;

pub(super) const BUDGET: usize = 1 << 27;

/// Provision a closed kernel at the chosen stage. A declined reduction
/// leaves the original rows in the solve.
pub trait Reduction {
    fn evaluate(kernel: &Kernel<'_>) -> Option<u64>;
}

impl Reduction for Concrete {
    fn evaluate(kernel: &Kernel<'_>) -> Option<u64> {
        kernel.concrete()
    }
}

struct Scalars<'a, M> {
    entry: &'a AbstractFrame,
    before: Option<&'a Snapshot>,
    miss: M,
    failed: bool,
}

impl<S: NumericStage + crate::staged::ArenaStage> Inputs<S> for Scalars<'_, S::Miss> {
    type Control = Option<S::Cond>;
    fn constant(&self, operand: Operand) -> Option<Value> {
        self.entry.pooled(operand)?.immediate()
    }
    fn pair(&self, [left, right]: [Operand; 2]) -> Option<PairFact> {
        let slots = &self.before?.slots;
        let ty = |operand: Operand| Some(slots.get(operand.register_index()?.index())?.ty);
        abstract_arith::comparison(ty(left)?, ty(right)?)
    }
    fn observe(&mut self, stage: &mut S, word: S::Word) {
        let known = stage.ne_imm(word, Value::DELETED.to_bits());
        self.failed |= stage.guard(known, self.miss).is_none();
    }
    fn miss(&self) -> S::Miss {
        self.miss
    }
    fn edge(&self, condition: Option<S::Cond>) -> Self::Control {
        condition
    }
    fn truth(&self, stage: &mut S, word: S::Word) -> Option<S::Cond> {
        let (unknown, truth) = crate::staged::value::tagged_truthiness(stage, word);
        let decided = stage.not(unknown);
        stage.guard(decided, self.miss)?;
        Some(truth)
    }
}
impl<S: NumericStage + crate::staged::ArenaStage> AllocationFrame<S> for Registers<Scalars<'_, S::Miss>, S::Word> {}

/// Only the solver constructs a closed kernel. The provider supplies
/// storage for block parameters, code and the common miss continuation.
pub struct Kernel<'a>(Plan<'a>);

enum Plan<'a> {
    Scalar(Scalar<'a>),
    Cycle(&'a super::repeat::Cycle),
}

struct Scalar<'a> {
    code: &'a [WideInstruction],
    blocks: &'a Blocks,
    before: &'a [Option<Snapshot>],
    context: DecodeContext<'a>,
    entry: &'a AbstractFrame,
    budget: usize,
}

fn admitted(ins: WideInstruction, context: DecodeContext<'_>) -> Option<()> {
    let row = Row::decode(ins, context)?;
    if ins.returns_from_frame() && !matches!(row, Row::Return { .. }) {
        return None;
    }
    match row {
        Row::LoadConst { constant, .. } => constant.immediate().map(|_| ()),
        Row::Move { .. }
        | Row::Number(NumberOperation::Arithmetic(_) | NumberOperation::Bitwise(_))
        | Row::Jump
        | Row::JumpIf { .. }
        | Row::CompareJump { .. }
        | Row::Return { .. } => Some(()),
        _ => None,
    }
}

impl calls::Execution<'_> {
    #[cold]
    pub(super) fn scalar<R: Reduction>(&self, body: &Solved, budget: &mut usize) -> Option<Slot> {
        let index = body.source as usize;
        let function = self.program.function(index);
        if !body.returned.ty.is_subtype(Type::NUMBER)
            || singleton(body.returned).is_some()
            || function.fixed_parameters() != usize::from(function.params)
            || index == self.solution.entry
            || *budget == 0
        {
            return None;
        }
        let source = self.solution.bodies[index].as_ref()?;
        let entry = body.entries.first()?.as_ref()?;
        let kernel = Scalar {
            code: &source.code,
            blocks: &source.blocks,
            before: &body.before,
            entry,
            context: self.context,
            budget: *budget,
        };
        for &ins in kernel.code {
            admitted(ins, self.context)?;
        }
        let result = R::evaluate(&Kernel(Plan::Scalar(kernel))).unwrap_or(0);
        *budget = (result >> u32::BITS) as usize;
        (*budget > 0).then(|| Slot::of_ints(IntRange::singleton(result as i32)))
    }
}

struct Block<'a> {
    kernel: &'a Kernel<'a>,
    index: usize,
}
pub(super) type Exit<W, C> = ControlFlow<W, (Option<C>, usize, Vec<W>)>;

impl<S: NumericStage + crate::staged::ArenaStage> StagedRow<S> for Block<'_> {
    type Input = Vec<S::Word>;
    type Output = Option<Exit<S::Word, S::Cond>>;
    type Effects = S::Miss;

    fn run(&self, stage: &mut S, mut words: Self::Input, miss: &mut S::Miss) -> Self::Output {
        let k = match &self.kernel.0 {
            Plan::Scalar(k) => k,
            Plan::Cycle(c) => return c.block(stage, self.index, words),
        };
        let range = k.blocks.ranges[self.index].clone();
        let fuel = words.pop()?;
        let within = stage.ugt_imm(fuel, range.len() as u64);
        stage.guard(within, *miss)?;
        let rest = stage.add_imm(fuel, 0u64.wrapping_sub(range.len() as u64));
        let mut frame = k.frame::<S>(words, *miss);
        for pc in range.clone() {
            let ins = k.code[pc];
            let row = Operation::decode(ins, k.context)?;
            if let Operation::Return { source } = row {
                let word = frame.registers[(source).index()];
                return result(stage, word, rest, *miss).map(ControlFlow::Break);
            }
            frame.inputs.before = k.before.get(pc)?.as_ref();
            let step = step(stage, &mut frame, row);
            if frame.inputs.failed {
                return None;
            }
            if let Step::Control(condition) = step {
                let target = k.target(ins.jump_target() as usize)?;
                frame.registers.push(rest);
                return Some(ControlFlow::Continue((condition, target, frame.registers)));
            }
            if matches!(step, Step::Unresolved) {
                return None;
            }
        }
        frame.registers.push(rest);
        Some(ControlFlow::Continue((
            None,
            k.target(range.end)?,
            frame.registers,
        )))
    }
}

/// Success carries a positive row balance above the exact signed low word.
/// Zero denotes a failed proof, even when every result bit is zero.
fn result<S: Stage>(stage: &mut S, word: S::Word, rest: S::Word, miss: S::Miss) -> Option<S::Word> {
    let upper = crate::staged::value::upper_word(stage, word);
    let int = crate::staged::value::upper_is_int(stage, upper);
    stage.guard(int, miss)?;
    let high = stage.mul_imm(rest, 1u64 << u32::BITS);
    let low = stage.and_imm(word, u64::from(u32::MAX));
    Some(stage.or(high, low))
}

impl Scalar<'_> {
    fn frame<S: NumericStage + crate::staged::ArenaStage>(
        &self,
        registers: Vec<S::Word>,
        miss: S::Miss,
    ) -> Registers<Scalars<'_, S::Miss>, S::Word> {
        Registers {
            registers,
            inputs: Scalars {
                entry: self.entry,
                before: None,
                miss,
                failed: false,
            },
        }
    }
    fn target(&self, pc: usize) -> Option<usize> {
        self.code.get(pc)?;
        let index = self.blocks.block_of[pc];
        (self.blocks.ranges[index].start == pc).then_some(index)
    }
    pub fn shape(&self) -> (usize, usize) {
        (self.blocks.ranges.len(), self.entry.slots.len() + 1)
    }

    #[cold]
    fn initial<S: Stage>(&self, s: &mut S) -> Vec<S::Word> {
        let values = self.entry.slots.iter().map(|&slot| {
            singleton(slot)
                .map_or(Value::DELETED, |n| Value::integer(n as i32))
                .to_bits()
        });
        values
            .chain([self.budget as u64])
            .map(|word| s.constant(word))
            .collect()
    }
}

impl<'a> Kernel<'a> {
    pub(super) fn cycle(cycle: &'a super::repeat::Cycle) -> Self {
        Self(Plan::Cycle(cycle))
    }

    pub fn shape(&self) -> (usize, usize) {
        match &self.0 {
            Plan::Scalar(k) => k.shape(),
            Plan::Cycle(c) => c.shape(),
        }
    }

    fn initial<S: Stage>(&self, stage: &mut S) -> Vec<S::Word> {
        match &self.0 {
            Plan::Scalar(k) => k.initial(stage),
            Plan::Cycle(c) => c.initial(stage),
        }
    }

    pub fn concrete(&self) -> Option<u64> {
        let heap = crate::heap::Heap::new();
        let mut stage = Concrete::reading(&heap);
        let mut words = self.initial(&mut stage);
        let mut index = 0;
        loop {
            let block = Block {
                kernel: self,
                index,
            };
            match block.run(&mut stage, words, &mut ())? {
                ControlFlow::Break(result) => return Some(result),
                ControlFlow::Continue((condition, target, next)) => {
                    index = if condition == Some(false) {
                        index + 1
                    } else {
                        target
                    };
                    words = next;
                }
            }
        }
    }

    pub fn emit<S: NumericStage + crate::staged::ArenaStage + FlowStage>(
        &self,
        s: &mut S,
        blocks: &[S::Block],
        mut miss: S::Miss,
        mut enter: impl FnMut(&mut S, S::Block) -> Vec<S::Word>,
    ) -> Option<()> {
        let initial = self.initial(s);
        s.jump(*blocks.first()?, &initial);
        for (index, &label) in blocks.iter().enumerate() {
            let block = Block {
                kernel: self,
                index,
            };
            let words = enter(s, label);
            match block.run(s, words, &mut miss)? {
                ControlFlow::Break(result) => s.ret(&[result]),
                ControlFlow::Continue((None, target, args)) => s.jump(blocks[target], &args),
                ControlFlow::Continue((Some(cond), target, args)) => s.branch(
                    cond,
                    (blocks[target], &args),
                    (*blocks.get(index + 1)?, &args),
                ),
            }
        }
        Some(())
    }
}
