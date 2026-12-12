//! The abstract solve of a closed program: each reached function solved by its rows
//! (`abstract_flow`) from the join of the frames its calls enter it with, each call defining its
//! result as the join of what its callees return, to the program's fixpoint. A callee is what the
//! call's callee word names: the closures its allocation sites make, or the function the record
//! names. Context-insensitive (0-CFA: Shivers, "Control-Flow Analysis of Higher-Order Languages",
//! 1991): one summary per function, widened as the block frames are.

use super::abstract_flow::{self, Solved};
use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_objects::ELEMENTS;
use super::abstract_stage::Abstract;
use super::{Allocation, Arguments, Callee, DecodeContext, Frame, Invocation, Receiver};
use crate::bytecode::{Register, ResidualProgram};
use crate::heap::Native;
use crate::typed_ir::Type;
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
        for released in stage.take_released() {
            let registers = program.function(released as usize).registers;
            let mut any = AbstractFrame::new(usize::from(registers), Slot::ANY);
            any.slots.fill(Slot::ANY);
            calls.enter(stage, released, any);
        }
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
/// they return; a call whose callee no word names releases what it is handed and returns any word.
#[cold]
pub(super) fn realize(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    (caller, frame): (u32, &mut AbstractFrame),
    site: Invocation,
) {
    let callee = callee_slot(stage, frame, &site);
    // Calling `null` or `undefined` raises: the call hands nothing on and defines nothing.
    if callee.ty.is_subtype(Type::NULLISH) {
        return;
    }
    let result = match stage.natives(callee) {
        Some(natives) => native_call(stage, program, frame, (&site, callee), &natives),
        None => script_call((stage, calls), program, (caller, frame), (&site, callee)),
    };
    frame.write(stage, site.result, result.value, result.ty);
}

/// A call of the closures `callee` names: each entered, the result what they return (a
/// construction's, its receiver where they return no object); released where `callee` names
/// anything else.
#[cold]
fn script_call(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    (caller, frame): (u32, &AbstractFrame),
    (site, callee): (&Invocation, Slot),
) -> Slot {
    let Some(callees) = callees(stage, callee, site.callee).filter(|callees| !callees.is_empty())
    else {
        return released(stage, program, frame, (site, callee));
    };
    let this = match site.receiver {
        Receiver::Allocated => stage.constructed(frame.at, callee),
        receiver => receiver_slot(stage, frame, receiver),
    };
    let returned = enter(
        (stage, calls),
        program,
        (caller, frame),
        (site, this),
        callees,
    );
    match site.receiver {
        Receiver::Allocated => constructed(stage, this, returned),
        _ => returned,
    }
}

/// A call of realm natives, by the effect their rows state: a `Math` function of Numbers answers a
/// Number, reading its arguments only as Numbers (an object argument's `valueOf` runs, so it is
/// released); `push` and `unshift` add their arguments to the receiver's elements and answer the
/// length; `pop` and `shift` answer one of its elements or `undefined`. Any other native is code
/// the solve does not see.
#[cold]
fn native_call(
    stage: &mut Abstract,
    program: &ResidualProgram,
    frame: &AbstractFrame,
    (site, callee): (&Invocation, Slot),
    natives: &[Native],
) -> Slot {
    let arguments: Vec<Slot> = passed(program, site)
        .into_iter()
        .map(|register| frame.slot(register))
        .collect();
    let receiver = receiver_slot(stage, frame, site.receiver);
    match site.receiver {
        Receiver::Allocated => released(stage, program, frame, (site, callee)),
        _ => native_effect(stage, natives, receiver, arguments)
            .unwrap_or_else(|| released(stage, program, frame, (site, callee))),
    }
}

/// What natives answer by the effect their rows state; `None` where no row states one.
#[cold]
fn native_effect(
    stage: &mut Abstract,
    natives: &[Native],
    receiver: Slot,
    arguments: Vec<Slot>,
) -> Option<Slot> {
    let all = |rule: fn(Native) -> bool| natives.iter().all(|native| rule(*native));
    let number = Slot {
        ty: Type::NUMBER,
        ..Slot::ANY
    };
    if all(Native::is_math_function) {
        stage.release(
            arguments
                .into_iter()
                .filter(|slot| !slot.ty.is_subtype(Type::NUMBER)),
        );
        return Some(number);
    }
    if all(Native::adds_elements) {
        arguments
            .into_iter()
            .for_each(|argument| stage.named_store(receiver, ELEMENTS, argument));
        return Some(number);
    }
    all(Native::takes_element).then(|| stage.element_of(receiver))
}

/// A call the solve cannot resolve: its callee, receiver and arguments are handed to code it does
/// not see (`Abstract::release`), and it returns any word.
#[cold]
fn released(
    stage: &mut Abstract,
    program: &ResidualProgram,
    frame: &AbstractFrame,
    (site, callee): (&Invocation, Slot),
) -> Slot {
    let receiver = receiver_slot(stage, frame, site.receiver);
    let passed = passed(program, site)
        .into_iter()
        .map(|register| frame.slot(register));
    stage.release(
        [callee, receiver]
            .into_iter()
            .chain(passed)
            .collect::<Vec<_>>(),
    );
    Slot::ANY
}

/// Enters each of `callees` from `frame` by `site` with receiver `this`: the join of what they
/// return.
#[cold]
fn enter(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    (caller, frame): (u32, &AbstractFrame),
    (site, this): (&Invocation, Slot),
    callees: Vec<u32>,
) -> Slot {
    let mut result = Slot::UNSET;
    for callee in callees {
        calls.enter(stage, callee, entered(program, frame, (site, this), callee));
        let callers = &mut calls.callers[callee as usize];
        if !callers.contains(&caller) {
            callers.push(caller);
        }
        result = result.join(stage, calls.returned[callee as usize]);
    }
    result
}

/// A construction's value: its receiver, or what the constructor returns where that may be an
/// object.
fn constructed(stage: &mut Abstract, this: Slot, returned: Slot) -> Slot {
    match returned.ty.is_subtype(Type::IMMEDIATE) {
        true => this,
        false => this.join(
            stage,
            Slot {
                ty: returned.ty.join(this.ty),
                ..returned
            },
        ),
    }
}

/// The value a call's callee is: its register's, or the method its receiver's atom reads.
fn callee_slot(stage: &mut Abstract, frame: &AbstractFrame, site: &Invocation) -> Slot {
    match site.callee {
        Callee::Register(register) => frame.slot(register),
        Callee::Method { atom, .. } => {
            let receiver = receiver_slot(stage, frame, site.receiver);
            stage.named_load(receiver, atom)
        }
        Callee::Known(_) => Slot::ANY,
    }
}

/// The receiver a call binds as `this`: a register's value, the activation's `this` or the field
/// of it a path reads; any value otherwise.
fn receiver_slot(stage: &mut Abstract, frame: &AbstractFrame, receiver: Receiver) -> Slot {
    match receiver {
        Receiver::Register(register) => frame.slot(register),
        Receiver::This { path: None } => frame.this,
        Receiver::This {
            path: Some((atom, _)),
        } => stage.named_load(frame.this, atom),
        _ => Slot::ANY,
    }
}

/// The functions `callee` may be: the closures every site its value names makes, or the function
/// the record names; `None` where any site it may name makes no closure.
#[cold]
fn callees(stage: &Abstract, value: Slot, callee: Callee) -> Option<Vec<u32>> {
    if let Callee::Known(function) = callee {
        return Some(vec![u32::from(function)]);
    }
    stage
        .sites(value.value)
        .iter()
        .map(|&site| match stage.allocation(site) {
            Allocation::Closure { function } => Some(function),
            _ => None,
        })
        .collect()
}

/// The registers `site` passes as its arguments, in order.
#[cold]
fn passed(program: &ResidualProgram, site: &Invocation) -> Vec<Register> {
    match site.arguments {
        Arguments::Window { first, count } => (0..count).map(|at| first + at).collect(),
        Arguments::List(list) => list.registers(&program.method_arguments).to_vec(),
    }
}

/// The frame `callee` is entered with from `frame` by `site`: its parameters the call's
/// arguments, its `this` the call's receiver, and every other register any word.
fn entered(
    program: &ResidualProgram,
    frame: &AbstractFrame,
    (site, this): (&Invocation, Slot),
    callee: u32,
) -> AbstractFrame {
    let function = program.function(callee as usize);
    let mut entry = AbstractFrame::new(usize::from(function.registers), this);
    entry.slots.fill(Slot::ANY);
    for (slot, register) in entry
        .slots
        .iter_mut()
        .zip(passed(program, site))
        .take(usize::from(function.params))
    {
        *slot = frame.slot(register);
    }
    entry
}
