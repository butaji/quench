//! The worklist of a program solve: each entered function solved in turn until none is dirty, and the functions the
//! released closures enter (`enter_released`).

use super::Calls;
use crate::staged::abstract_calls::{Passed, entered};
use crate::staged::abstract_flow::{Body, Solved};
use crate::staged::abstract_frame::Slot;
use crate::staged::abstract_stage::Abstract;
use crate::staged::program_set::ProgramSet;

/// Solves the entered functions until none is dirty: each body is decoded once, and after each solve the functions
/// the released closures enter run (`enter_released`). Solve-time only: the whole program solve runs this once.
#[cold]
pub(super) fn solve_worklist(
    stage: &mut Abstract,
    set: &ProgramSet<'_>,
    calls: &mut Calls,
    solved: &mut Vec<Option<Solved>>,
) -> Vec<Option<Box<Body<'static>>>> {
    let mut bodies: Vec<Option<Box<Body>>> = (0..set.function_count()).map(|_| None).collect();
    while let Some(index) = calls.next() {
        let Some(entry) = calls.entries[index].clone() else {
            continue;
        };
        stage.readers.current = Some(index);
        let source = calls.source(index as u32);
        let body = bodies[source as usize].get_or_insert_with(|| prepared_body(stage, set, source));
        if source as usize != index {
            stage.allocation_prefix(index as u32, &body.blocks);
        }
        let mut function = body.solve(
            stage,
            set.context(source),
            (source, entry),
            Some((set, index as u32, &mut *calls)),
        );
        function.edge_checks = calls.take_edges();
        calls.initial(stage, set, index, &function);
        calls.returns(stage, index, &mut function);
        calls.throws(stage, index, &function.exits);
        solved.resize_with(calls.entries.len(), || None);
        solved[index] = Some(function);
        enter_released(stage, set, calls);
        stage.schedule(&mut calls.dirty, solved.as_slice());
    }
    bodies
}

/// The body of function `source`, decoded under its file's context and given its thresholds: built on its first solve.
#[cold]
fn prepared_body(stage: &mut Abstract, set: &ProgramSet<'_>, source: u32) -> Box<Body<'static>> {
    stage.prepare_scope(set, source as usize);
    let function = set.record(source);
    let body = Box::new(Body::new(
        function,
        set.context(source),
        set.instructions(source).into(),
    ));
    body.thresholds(stage, set.context(source));
    body
}

/// A function whose closure was released may be called by anything with anything.
#[cold]
fn enter_released(stage: &mut Abstract, set: &ProgramSet<'_>, calls: &mut Calls) {
    let anything = Passed {
        listed: Vec::new(),
        rest: Slot::ANY,
    };
    for released in stage.take_released() {
        stage.observe_call(released, None);
        let mut any = entered(
            stage,
            (set.record(released), released),
            (Slot::ANY, &anything),
            |_, _, value| value,
        );
        stage.callback_entry(released, &mut any);
        calls.enter(stage, set, released, any);
        calls.pass_extras(stage, set, released, &anything);
    }
}
