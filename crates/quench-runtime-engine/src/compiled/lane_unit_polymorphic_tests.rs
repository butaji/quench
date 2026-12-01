//! A caller's call that several alternatives inline keeps its own `Call` after the last of them.

use super::lane_unit::{CallTarget, CalleeBinding, MAX_UNIT_INLINED_INSTRUCTIONS, Origin, unit};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::Class;

#[test]
fn a_polymorphic_site_with_an_unbodied_target_keeps_its_call_after_the_last_alternative() {
    let source = polymorphic_source();
    let program = quench_runtime::Engine::specialize(&source, "polymorphic-miss.js").unwrap();
    let caller = named_function(&program, "caller");
    let probes = probe_functions(&program);
    assert_eq!(probes.len(), 4);
    let call_pc = first_call_pc(&program, caller);
    let targets = |function: u32, pc: u32| {
        if function == caller as u32 && pc == call_pc {
            probes
                .iter()
                .map(|&function| CallTarget {
                    function,
                    callee: CalleeBinding::Function,
                })
                .collect()
        } else {
            Vec::new()
        }
    };
    let planned = unit(
        &program,
        caller as u32,
        program.function(caller),
        &targets,
        &|id| program.function_get(id as usize),
    )
    .unwrap();
    assert_eq!(
        planned.frames.len(),
        3,
        "the three small targets inline, the fourth has no body in the unit"
    );
    assert_alternatives_precede_call(&program, caller, call_pc, &planned);
    keep_call_with_few_targets(&program, caller, &targets);
}

/// The id of the function named `name` in `program`.
fn named_function(program: &quench_runtime::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}

/// The ids of the functions named `probe` in `program`.
fn probe_functions(program: &quench_runtime::ResidualProgram) -> Vec<u32> {
    program
        .functions
        .iter()
        .enumerate()
        .filter(|(_, body)| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "probe")
        })
        .map(|(id, _)| id as u32)
        .collect()
}

/// The program counter of the first call instruction of the function `caller`.
fn first_call_pc(program: &quench_runtime::ResidualProgram, caller: usize) -> u32 {
    program
        .function(caller)
        .code
        .iter()
        .position(|packed| {
            program
                .function(caller)
                .widened(*packed)
                .op()
                .class()
                .eq(Class::Call)
        })
        .unwrap() as u32
}

/// Several linked targets keep the call even when every one of them inlines.
fn keep_call_with_few_targets(
    program: &quench_runtime::ResidualProgram,
    caller: usize,
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
) {
    // Several linked targets keep the call even when every one of them inlines.
    let few = |function: u32, pc: u32| {
        targets(function, pc)
            .into_iter()
            .take(3)
            .collect::<Vec<_>>()
    };
    let planned = unit(
        &program,
        caller as u32,
        program.function(caller),
        &few,
        &|id| program.function_get(id as usize),
    )
    .unwrap();
    assert!(
        planned
            .instructions
            .iter()
            .any(|instruction| instruction.op().class().eq(Class::Call)),
        "several linked targets keep the call"
    );
}

#[test]
fn a_budget_for_one_callee_inlines_the_heavier_call_site() {
    use super::lane_unit::{with_budget, with_trips};
    // The cold site comes first in program order; the hot one is in a loop.
    let source = "class A{p(x){return x+1;}} class B{q(x){return x+2;}} \
        function caller(a,b){let r=a.p(1);let s=0;for(let i=0;i<100;i++){s=s+b.q(i);}return r+s;}";
    let program = quench_runtime::Engine::specialize(source, "site-weights.js").unwrap();
    let (caller, cold, hot) = (
        function_id_named(&program, "caller"),
        function_id_named(&program, "p"),
        function_id_named(&program, "q"),
    );
    let calls = call_sites(&program, caller);
    assert_eq!(calls.len(), 2);
    let targets = budget_targets(caller, cold, hot, calls);
    let body = |id: u32| program.function_get(id as usize);
    let budget = program.function(cold as usize).code.len();
    assert_eq!(
        program.function(hot as usize).code.len(),
        budget,
        "the callees cost alike"
    );
    let planned = budget_planned(&program, caller, budget, &targets, &body);
    assert_eq!(
        inlined_functions(&planned),
        [hot],
        "the loop's site takes the budget"
    );
    // With room for both, program order and weight agree: both inline.
    let planned = budget_planned(&program, caller, 2 * budget, &targets, &body);
    assert_eq!(planned.frames.len(), 2);
    // A measured loop that took one trip weighs no more than the site before it: the earlier site wins the tie.
    let planned = trip_planned(&program, caller, budget, &targets, &body);
    assert_eq!(inlined_functions(&planned), [cold]);
}

/// The id of the function named `name` in `program`.
fn function_id_named(program: &quench_runtime::ResidualProgram, name: &str) -> u32 {
    program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap() as u32
}

/// The program counters of the call instructions of the function `caller`.
fn call_sites(program: &quench_runtime::ResidualProgram, caller: u32) -> Vec<u32> {
    program
        .function(caller as usize)
        .code
        .iter()
        .enumerate()
        .filter(|(_, packed)| {
            program
                .function(caller as usize)
                .widened(**packed)
                .op()
                .class()
                .eq(Class::Call)
        })
        .map(|(pc, _)| pc as u32)
        .collect()
}

/// The call targets of the two sites of `caller`: `cold` at the first call, `hot` at the second.
fn budget_targets(
    caller: u32,
    cold: u32,
    hot: u32,
    calls: Vec<u32>,
) -> impl Fn(u32, u32) -> Vec<CallTarget> {
    move |function: u32, pc: u32| match (function == caller, pc) {
        (true, pc) if pc == calls[0] => vec![CallTarget {
            function: cold,
            callee: CalleeBinding::Function,
        }],
        (true, pc) if pc == calls[1] => vec![CallTarget {
            function: hot,
            callee: CalleeBinding::Function,
        }],
        _ => Vec::new(),
    }
}

/// The functions of the frames a lane unit inlines, in order.
fn inlined_functions(planned: &crate::compiled::lane_unit::Unit) -> Vec<u32> {
    planned
        .frames
        .iter()
        .map(|frame| frame.target.function)
        .collect()
}

/// The unit `caller` plans under `budget` for its call `targets` and bodies `body`.
fn budget_planned<'p>(
    program: &'p quench_runtime::ResidualProgram,
    caller: u32,
    budget: usize,
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
    body: &dyn Fn(u32) -> Option<&'p quench_runtime::bytecode::Function>,
) -> crate::compiled::lane_unit::Unit {
    with_budget(
        program,
        caller,
        program.function(caller as usize),
        budget,
        targets,
        body,
    )
    .unwrap()
}

/// The unit `caller` plans when a measured loop took one trip under `budget`.
fn trip_planned<'p>(
    program: &'p quench_runtime::ResidualProgram,
    caller: u32,
    budget: usize,
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
    body: &dyn Fn(u32) -> Option<&'p quench_runtime::bytecode::Function>,
) -> crate::compiled::lane_unit::Unit {
    with_trips(
        program,
        caller,
        program.function(caller as usize),
        (
            budget,
            super::tier_policy::STATIC_ROWS
                .lane_body
                .max_inlined_instructions,
        ),
        targets,
        &|_, _| Some(1),
        body,
    )
    .unwrap()
}

/// The source of the polymorphic site with four probes, the last of which has a body too large to inline.
fn polymorphic_source() -> String {
    let big = "this.n=this.n+1;".repeat(MAX_UNIT_INLINED_INSTRUCTIONS);
    format!(
        "class A{{probe(x){{return x+1;}}}} class B{{probe(x){{return x+2;}}}} class C{{probe(x){{return x+3;}}}} \
        class D{{probe(x){{{big}return x;}}}} function caller(o,x){{let r=o.probe(x);return r+1;}}"
    )
}

/// The planned alternatives of `caller`s polymorphic call at `call_pc`: each alternative precedes the call.
fn assert_alternatives_precede_call(
    program: &quench_runtime::ResidualProgram,
    caller: usize,
    call_pc: u32,
    planned: &crate::compiled::lane_unit::Unit,
) {
    let call = planned
        .instructions
        .iter()
        .zip(&planned.origins)
        .position(|(instruction, origin)| {
            instruction.op().class().eq(Class::Call) && *origin == Origin::Caller(call_pc)
        })
        .expect("the original call follows the alternatives");
    assert_eq!(
        planned.frames.last().unwrap().alternative,
        Some(call),
        "the last alternative's miss is the call"
    );
    assert!(
        planned.frames[..2]
            .iter()
            .all(|frame| frame.alternative.is_some())
    );
    assert!(planned.register_masks(program, caller as u32).is_some());
}
