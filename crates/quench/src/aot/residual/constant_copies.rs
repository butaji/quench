//! Copies of a callee specialized to the numbers its call sites pass (Futamura's residual of a function per Static
//! input): where one site passes a constant that the callee's other sites do not, the parameter joins to a range, and
//! what the constant decides in the callee (a product by 1, a test of the argument) stays residual. A site that passes
//! constants the callee's join does not hold takes a copy of its own, shared with each site that passes the same
//! constants (`Specialized::group`), and the program is solved again with the copies (`kinds::analyze`). Only a
//! callee that loops takes copies: its work, not its call, is what a constant shortens.
use super::bodies::Specialized;
use super::kinds::{Analysis, Val};
use quench_runtime::bytecode::{ResidualProgram, WideInstruction};
use quench_runtime::staged::meaning;

/// The number a kind holds alone, as its binary64's bits (`-0` apart from `+0`); `None` for any other kind.
fn constant(kind: &Val) -> Option<u64> {
    match kind {
        Val::Int(range) if range.min == range.max => Some((range.min as f64).to_bits()),
        Val::Real(low, high, _, false) if low.to_bits() == high.to_bits() => Some(low.to_bits()),
        _ => None,
    }
}

/// Whether `code` loops: an instruction may continue at or before itself.
fn loops(code: &[WideInstruction]) -> bool {
    code.iter().enumerate().any(|(pc, instruction)| {
        super::loop_forms::successors(pc, *instruction)
            .iter()
            .any(|next| *next <= pc)
    })
}

/// A call site's constant arguments: one per parameter of the callee, `None` where the site passes no constant or the
/// callee's join already holds that constant alone.
fn site_constants(params: &[Val], arguments: &[Val]) -> Vec<Option<u64>> {
    params
        .iter()
        .enumerate()
        .map(|(at, param)| {
            let passed = constant(arguments.get(at).unwrap_or(&Val::Undefined))?;
            (constant(param) != Some(passed)).then_some(passed)
        })
        .collect()
}

/// The callee of a call `instruction` whose state names one closure, if it may run as a copy (`Specialized`) from
/// `caller`: a plain closure's copy reads only static captures (`kinds::copy_target`), a bound one's reads its captures
/// through the record its call passes (`Bodies::bound_specializable`). Neither reads `arguments` here.
fn copyable_callee(
    program: &ResidualProgram,
    analysis: &Analysis,
    caller: u32,
    (pc, instruction, state): (usize, WideInstruction, &[Val]),
) -> Option<u32> {
    if !meaning::is_call(instruction) {
        return None;
    }
    let bodies = &analysis.bodies;
    let copyable = match state.get(usize::from(instruction.register_b()))? {
        Val::Closure(callee) => {
            let target =
                super::kinds::copy_target((program, bodies, &analysis.facts), caller, *callee);
            (target == Some((*callee, None))).then_some(*callee)
        }
        Val::Bound(callee) => (caller != *callee
            && (*callee as usize) < program.function_count()
            && bodies.bound_specializable(program, *callee))
        .then_some(*callee),
        _ => None,
    }?;
    (bodies.callee(caller, pc, copyable) == copyable
        && !bodies.reads_arguments(copyable)
        && loops(bodies.code(copyable)))
    .then_some(copyable)
}

/// The constants a call site passes its callee beyond the callee's join (`site_constants`), `None` where it passes none.
fn passed_constants(
    analysis: &Analysis,
    callee: u32,
    instruction: WideInstruction,
    state: &[Val],
) -> Option<Vec<Option<u64>>> {
    let Some(Some(known)) = analysis.functions.get(callee as usize) else {
        return None;
    };
    let window = instruction.call_window();
    let arguments: Vec<Val> = (0..window.count)
        .map(|at| {
            state
                .get(usize::from(window.base + at))
                .copied()
                .unwrap_or(Val::Top)
        })
        .collect();
    let constants = site_constants(&known.params, &arguments);
    constants.iter().any(Option::is_some).then_some(constants)
}

/// The groups of sites found so far: each callee, the constants its sites pass, and the first such site.
type Groups = Vec<(u32, Vec<Option<u64>>, (u32, u32))>;

/// The copy the call `instruction` at `site` takes, of the group of the first site passing its callee the same
/// constants; `None` where it takes none (`copyable_callee`, `passed_constants`).
fn site_split(
    (program, analysis): (&ResidualProgram, &Analysis),
    groups: &mut Groups,
    (caller, pc): (u32, usize),
    (instruction, state): (WideInstruction, &[Val]),
) -> Option<Specialized> {
    let callee = copyable_callee(program, analysis, caller, (pc, instruction, state))?;
    let constants = passed_constants(analysis, callee, instruction, state)?;
    let site = (caller, pc as u32);
    let group = match groups
        .iter()
        .find(|(group, passed, _)| *group == callee && *passed == constants)
    {
        Some((_, _, first)) => *first,
        None => {
            groups.push((callee, constants, site));
            site
        }
    };
    Some(Specialized {
        caller,
        pc: site.1,
        callee,
        group,
        argc: None,
        maker: None,
    })
}

/// The sites of `analysis` that take a constant copy of their callee: each call of one closure that is no copy yet, to
/// a loop that may run as a copy (`copyable_callee`), passed a constant its join lacks (`site_split`).
pub(super) fn splits(program: &ResidualProgram, analysis: &Analysis) -> Vec<Specialized> {
    let mut groups = Groups::new();
    let mut found = Vec::new();
    for (caller, kinds) in analysis.functions.iter().enumerate() {
        let (Some(kinds), caller) = (kinds, caller as u32) else {
            continue;
        };
        let code = analysis.bodies.code(caller);
        for (pc, (instruction, state)) in code.iter().zip(kinds.states.iter()).enumerate() {
            let Some(state) = state.as_deref() else {
                continue;
            };
            found.extend(site_split(
                (program, analysis),
                &mut groups,
                (caller, pc),
                (*instruction, state),
            ));
        }
    }
    found
}
