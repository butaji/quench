//! The worklist of a program solve: each entered function solved in turn until none is dirty, and the functions the
//! released module cells enter (`enter_released`).

use super::Calls;
use super::abstract_calls::{Passed, entered};
use super::abstract_flow::{Body, Solved};
use super::abstract_frame::Slot;
use super::abstract_stage::Abstract;
use super::module_cells::release_exports;
use super::program_set::ProgramSet;

/// Solves the entered functions until none is dirty: each body is decoded once, and after each solve the cells of
/// the module `module` that `exports` names are released to unknown code (`release_exports`).
pub(super) fn solve_worklist(
    stage: &mut Abstract,
    set: &ProgramSet<'_>,
    calls: &mut Calls,
    solved: &mut Vec<Option<Solved>>,
    (module, exports): (u32, &[u16]),
) {
    let mut bodies: Vec<Option<Box<Body>>> = (0..set.function_count()).map(|_| None).collect();
    while let Some(index) = calls.next() {
        let Some(entry) = calls.entries[index].clone() else {
            continue;
        };
        stage.readers.current = Some(index);
        let source = calls.source(index as u32);
        let body = bodies[source as usize].get_or_insert_with(|| {
            stage.prepare_scope(set, source as usize);
            let function = set.record(source);
            Box::new(Body::new(function, set.context(source), set.instructions(source).into()))
        });
        let function = body.solve(
            stage,
            set.context(source),
            (source, entry),
            Some((set, index as u32, &mut *calls)),
        );
        calls.returns(stage, index, &function);
        calls.throws(stage, index, function.exits.abrupt);
        solved.resize_with(calls.entries.len(), || None);
        solved[index] = Some(function);
        release_exports(stage, module, exports);
        enter_released(stage, set, calls);
        stage.schedule(&mut calls.dirty, solved.as_slice());
    }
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
        let mut any = entered(stage, set, (Slot::ANY, &anything), released);
        stage.callback_entry(released, &mut any);
        calls.enter(stage, set, released, any);
        calls.pass_extras(stage, set, released, &anything);
    }
}
