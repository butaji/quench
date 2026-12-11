//! The abstract solve of a closed program: each reached function solved by its rows
//! (`abstract_flow`) from the join of the frames its calls enter it with, each call defining its
//! result as the join of what its callees return, to the program's fixpoint. A callee is what the
//! call's callee word names: the closures its allocation sites make, or the function the record
//! names. Context-insensitive (0-CFA: Shivers, "Control-Flow Analysis of Higher-Order Languages",
//! 1991): one summary per function, widened as the block frames are.

use super::abstract_flow::{self, Solved};
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_stage::Abstract;
use super::{Allocation, Arguments, Callee, DecodeContext, Frame, Invocation, Receiver};
use crate::bytecode::ResidualProgram;
use crate::typed_ir::WIDENING_ROUNDS;

/// What the program solve knows of each function: the frame its calls enter it with, what it
/// returns, the functions that call it, and whether it must be solved again.
#[derive(Default)]
pub struct Calls {
    entries: Vec<Option<AbstractFrame>>,
    returned: Vec<Slot>,
    rounds: Vec<u32>,
    callers: Vec<Vec<u32>>,
    dirty: crate::bitset::BitSet,
}

impl Calls {
    #[cold]
    fn new(functions: usize) -> Self {
        Self {
            entries: vec![None; functions],
            returned: vec![Slot::UNSET; functions],
            rounds: vec![0; functions],
            callers: vec![Vec::new(); functions],
            dirty: crate::bitset::BitSet::new(functions),
        }
    }

    /// Joins `frame` into the frame function `callee` is entered with; its next solve starts there
    /// where that grew.
    #[cold]
    fn enter(&mut self, stage: &mut Abstract, callee: u32, frame: AbstractFrame) {
        let index = callee as usize;
        let grew = match &mut self.entries[index] {
            Some(known) => {
                let before = known.clone();
                let grew = known.join(stage, &frame);
                known.rounds += u32::from(grew);
                if known.rounds > u32::from(WIDENING_ROUNDS) {
                    known.widen(&before);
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
            joined = Slot::ANY;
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
    stage.bind_program(program);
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

/// Realizes the call `site` the row of function `caller` reached on `frame`: enters each callee
/// its callee word names with the call's arguments and defines the result as the join of what
/// they return; a call whose callee no word names returns any word and may write any cell.
#[cold]
pub(super) fn realize(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    (caller, frame): (u32, &mut AbstractFrame),
    site: Invocation,
) {
    let result = match callees(stage, frame, site.callee) {
        Some(callees) if !callees.is_empty() => {
            let mut result = Slot::UNSET;
            for callee in callees {
                let entry = entered(program, frame, &site, callee);
                calls.enter(stage, callee, entry);
                let callers = &mut calls.callers[callee as usize];
                if !callers.contains(&caller) {
                    callers.push(caller);
                }
                result = result.join(stage, calls.returned[callee as usize]);
            }
            result
        }
        _ => {
            stage.escape();
            Slot::ANY
        }
    };
    frame.write(stage, site.result, result.value, result.ty);
}

/// The functions `callee` may be: the closures every site its word names makes, or the function
/// the record names; `None` where any site it may name makes no closure, or it is a method.
#[cold]
fn callees(stage: &Abstract, frame: &AbstractFrame, callee: Callee) -> Option<Vec<u32>> {
    match callee {
        Callee::Register(register) => {
            let value = frame.slots.get(usize::from(register))?.value;
            stage
                .sites(value)
                .iter()
                .map(|&site| match stage.allocation(site) {
                    Allocation::Closure { function } => Some(function),
                    _ => None,
                })
                .collect()
        }
        Callee::Known(function) => Some(vec![u32::from(function)]),
        Callee::Method { .. } => None,
    }
}

/// The frame `callee` is entered with from `frame` by `site`: its parameters the call's
/// arguments, its `this` the call's receiver, and every other register any word.
fn entered(
    program: &ResidualProgram,
    frame: &AbstractFrame,
    site: &Invocation,
    callee: u32,
) -> AbstractFrame {
    let function = program.function(callee as usize);
    let this = match site.receiver {
        Receiver::Register(register) => frame
            .slots
            .get(usize::from(register))
            .copied()
            .unwrap_or(Slot::ANY),
        Receiver::This { path: None } => frame.this,
        _ => Slot::ANY,
    };
    let mut entry = AbstractFrame::new(usize::from(function.registers), this);
    entry.slots.fill(Slot::ANY);
    if let Arguments::Window { first, count } = site.arguments {
        let passed = (0..count.min(function.params))
            .map(|at| frame.slots.get(usize::from(first + at)).copied());
        for (slot, argument) in entry.slots.iter_mut().zip(passed) {
            *slot = argument.unwrap_or(Slot::ANY);
        }
    }
    entry
}
