//! The constructors that plan a function's unit under an inlining budget and emit it.

use super::super::*;
use super::Emitter;

/// `function` (`function_id`) with each call `targets` names (by function and PC), whose
/// callee `body` gives and qualifies, spliced in transitively under the default inlining
/// budget. A unit with no inlined call is the function itself.
pub fn unit<'f>(
    program: &quench_runtime::ResidualProgram,
    function_id: u32,
    function: &Function,
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
    body: &dyn Fn(u32) -> Option<&'f Function>,
) -> Option<Unit> {
    with_budget(
        program,
        function_id,
        function,
        MAX_UNIT_INLINED_INSTRUCTIONS,
        targets,
        body,
    )
}

/// Plan the same unit under a smaller inlining budget after code-size rejection.
pub fn with_budget<'f>(
    program: &quench_runtime::ResidualProgram,
    function_id: u32,
    function: &Function,
    budget: usize,
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
    body: &dyn Fn(u32) -> Option<&'f Function>,
) -> Option<Unit> {
    with_trips(
        program,
        function_id,
        function,
        (
            budget,
            crate::compiled::tier_policy::STATIC_ROWS
                .lane_body
                .max_inlined_instructions,
        ),
        targets,
        &|_, _| None,
        body,
    )
}

/// `with_budget` weighing each call site by the loop trip counts `trips` gives (by function
/// and loop header; `None` where the loop has not run), which `weights` spends the budget by.
#[allow(clippy::too_many_arguments)]
pub fn with_trips<'f>(
    program: &quench_runtime::ResidualProgram,
    function_id: u32,
    function: &Function,
    (budget, max_inlined): (usize, usize),
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
    trips: &dyn Fn(u32, u32) -> Option<u64>,
    body: &dyn Fn(u32) -> Option<&'f Function>,
) -> Option<Unit> {
    let caller_registers = function.registers;
    let mut planner = Planner {
        program,
        targets: &|function, pc| {
            targets(function, pc)
                .into_iter()
                .filter(|target| target.function != function_id)
                .collect()
        },
        body,
        registers: u32::from(caller_registers),
        budget,
        max_inlined,
        trips,
        weight: 1,
        path: Vec::new(),
        choice: weights::Choice::default(),
    };
    let plan = planner.plan_weighted(function_id, function, budget);
    let registers = u16::try_from(planner.registers).ok()?;
    let mut emitter = unit_emitter(&plan, caller_registers, registers);
    let root = Register::from_raw(0);
    emitter.emit(&plan, None, root, root, root, 0)?;
    Some(emitter.unit)
}

/// An emitter over an empty unit of the caller's `caller_registers` and `registers`, sized for `plan`'s code.
fn unit_emitter(plan: &SplicePlan, caller_registers: u16, registers: u16) -> Emitter {
    Emitter {
        unit: Unit {
            instructions: Vec::with_capacity(plan.length(UnitRole::Root) as usize),
            origins: Vec::with_capacity(plan.length(UnitRole::Root) as usize),
            frames: Vec::new(),
            markers: Vec::new(),
            caller_registers,
            registers,
            end: plan.code.len() as u32,
        },
    }
}
