//! The abstract solve of a closed program: each reached function solved by its rows
//! (`abstract_flow`) from the join of the frames its calls enter it with, each call defining its
//! result as the join of what its callees return, to the program's fixpoint. A callee is what the
//! call's callee word names: the closures its allocation sites make, or the function the record
//! names. Context-insensitive (0-CFA: Shivers, "Control-Flow Analysis of Higher-Order Languages",
//! 1991): one summary per function, widened as the block frames are.

use super::abstract_calls::{entered, Passed};
use super::abstract_flow::{self, Solved};
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_stage::Abstract;
use super::DecodeContext;
use crate::bytecode::ResidualProgram;
use crate::typed_ir::WIDENING_ROUNDS;

/// What the program solve knows of each function: the frame its calls enter it with, what it
/// returns, the functions that call it, and whether it must be solved again.
#[derive(Default)]
pub struct Calls {
    pub(super) entries: Vec<Option<AbstractFrame>>,
    pub(super) returned: Vec<Slot>,
    rounds: Vec<u32>,
    pub(super) callers: Vec<Vec<u32>>,
    /// What each function's calls pass past its parameters, which its `arguments` holds.
    pub(super) extras: Vec<Slot>,
    pub(super) dirty: crate::bitset::BitSet,
    /// The atoms each function stores on its receiver before the receiver can reach other code
    /// (`receiver_prefix`): what a construction calling it makes every record hold as its own.
    pub(super) prefix: Vec<Vec<u32>>,
}

impl Calls {
    #[cold]
    fn new(functions: usize) -> Self {
        Self {
            entries: vec![None; functions],
            returned: vec![Slot::UNSET; functions],
            rounds: vec![0; functions],
            callers: vec![Vec::new(); functions],
            extras: vec![Slot::UNSET; functions],
            dirty: crate::bitset::BitSet::new(functions),
            prefix: vec![Vec::new(); functions],
        }
    }

    /// Joins `frame` into the frame function `callee` is entered with; its next solve starts there
    /// where that grew.
    #[cold]
    pub(super) fn enter(&mut self, stage: &mut Abstract, callee: u32, frame: AbstractFrame) {
        let index = callee as usize;
        let grew = match &mut self.entries[index] {
            Some(known) => {
                let before = known.clone();
                let grew = known.join(stage, &frame);
                known.rounds += u32::from(grew);
                if known.rounds > u32::from(WIDENING_ROUNDS) {
                    known.widen(&before.slots);
                }
                grew
            }
            slot => {
                *slot = Some(frame);
                true
            }
        };
        if grew {
            self.dirty.insert(index);
        }
    }

    /// Joins `returned` into what function `index` returns; its callers run again where that grew.
    #[cold]
    fn returns(&mut self, stage: &mut Abstract, index: usize, returned: Slot) {
        let before = self.returned[index];
        let mut joined = before.join(stage, returned);
        if joined == before {
            return;
        }
        self.rounds[index] += 1;
        if self.rounds[index] > u32::from(WIDENING_ROUNDS) {
            joined = joined.widened(before);
        }
        self.returned[index] = joined;
        for &caller in &self.callers[index] {
            self.dirty.insert(caller as usize);
        }
    }

    /// The next function to solve: one whose entry grew, or whose callee's return did.
    fn next(&mut self) -> Option<usize> {
        self.dirty.pop_first()
    }
}

/// Solves `program` from function `entry` entered with `frame`: each reached function's solve.
#[cold]
pub fn solve(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    (entry, frame): (u32, AbstractFrame),
) -> Vec<Option<Solved>> {
    let functions = program.functions.len();
    let mut calls = Calls::new(functions);
    calls.prefix = (0..functions).map(|index| receiver_prefix(program, index, context)).collect();
    stage.bind_program(program);
    stage.enter_once(entry);
    let mut solved: Vec<Option<Solved>> = (0..functions).map(|_| None).collect();
    calls.enter(stage, entry, frame);
    while let Some(index) = calls.next() {
        let Some(entry) = calls.entries[index].clone() else {
            continue;
        };
        let function =
            abstract_flow::solve((stage, &mut calls), program, context, (index as u32, entry));
        calls.returns(stage, index, function.returned);
        solved[index] = Some(function);
        enter_released(stage, program, &mut calls);
        // The store is the program's: a cell that grew may change what any solved function read.
        if stage.grew() {
            for (index, done) in solved.iter().enumerate() {
                if done.is_some() {
                    calls.dirty.insert(index);
                }
            }
        }
    }
    solved
}

/// The atoms function `index` stores on `this` in its entry's straight line, before `this` is
/// read, passed or branched past: a construction's fresh record is reached by no other code
/// until then, so no read can see it without them. The line ends at the first instruction
/// other than a register, local or environment move, a constant, a Number operation or such a
/// store.
#[cold]
fn receiver_prefix(program: &ResidualProgram, index: usize, context: DecodeContext<'_>) -> Vec<u32> {
    use super::Operation;
    let mut atoms = Vec::new();
    for instruction in program.function(index).instructions() {
        match Operation::<(), ()>::decode(instruction, context) {
            Some(Operation::SetField { base: None, atom, .. }) => atoms.push(atom),
            Some(
                Operation::Move { .. }
                | Operation::LoadConst { .. }
                | Operation::LoadLocalPlain { .. }
                | Operation::StoreLocalPlain { .. }
                | Operation::InitializeLocal { .. }
                | Operation::LoadCallee { .. }
                | Operation::LoadCapture { .. }
                | Operation::LoadEnvLocal { .. }
                | Operation::Number(_),
            ) => {}
            _ => break,
        }
    }
    atoms
}

/// A function whose closure was released may be called by anything with anything.
#[cold]
fn enter_released(stage: &mut Abstract, program: &ResidualProgram, calls: &mut Calls) {
    let anything = Passed {
        listed: Vec::new(),
        rest: Slot::ANY,
    };
    for released in stage.take_released() {
        let any = entered(stage, program, (Slot::ANY, &anything), released);
        calls.enter(stage, released, any);
        calls.pass_extras(stage, program, released, &anything);
    }
}
