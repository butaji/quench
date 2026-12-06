//! The fixpoint over the program's functions (`analyze_bodies`): each round solves the reached functions and enters their
//! calls, until the kinds and the heap's facts settle, and the settled kinds are finished into the analysis.
use super::*;
use crate::aot::residual::{
    bodies::{Bodies, Specialized},
    heap::{self, Facts},
    regions,
    reuse::{self, Reuse},
    stdin_lines, union,
};

/// The state a fixpoint carries from round to round: each function's kinds, the heap's facts, and the bookkeeping that
/// reaches functions and reuses solves.
struct Fixpoint {
    functions: Vec<Option<FunctionKinds>>,
    facts: Facts,
    reach: Reach,
    reuse: Reuse,
}

/// Whether a round left the kinds to settle further (`Again`) or settled them (`Settled`).
enum Pass {
    Again,
    Settled,
}

impl Fixpoint {
    /// The start of a fixpoint: the module body is reached with `undefined` parameters, and the heap's facts know the
    /// program's classes and the prototypes its copies share.
    fn start(program: &ResidualProgram, bodies: &Bodies, entry: u32) -> Result<Self, String> {
        let mut functions: Vec<Option<FunctionKinds>> = vec![None; bodies.count()];
        let params = vec![Val::Undefined; usize::from(program.function(entry as usize).params)];
        *functions.get_mut(entry as usize).ok_or("no module body")? =
            Some(FunctionKinds::called(params, Val::Undefined));
        let mut facts = Facts::new(bodies.count(), bodies.classes(), entry);
        heap::share_prototypes(&mut facts, bodies.copy_origins());
        stdin_lines::link(program, entry, &mut facts);
        Ok(Self {
            functions,
            facts,
            reach: Reach::default(),
            reuse: Reuse::default(),
        })
    }
}

/// The kinds of `program` with its functions' instructions `bodies`: rounds until they settle (`settle_round`), then the
/// settled fixpoint is finished (`finish`).
pub(in crate::aot::residual) fn analyze_bodies(
    program: &ResidualProgram,
    bodies: Bodies,
    splits: &mut Vec<Specialized>,
) -> Result<Analysis, String> {
    let entry = module_body(program)?;
    let mut state = Fixpoint::start(program, &bodies, entry)?;
    for round in 0..MOST_ROUNDS {
        if let Pass::Settled = settle_round(&mut state, (program, &bodies, entry), round, splits)? {
            let Fixpoint {
                functions, facts, ..
            } = state;
            return finish(program, bodies, entry, functions, facts);
        }
    }
    // The refusals of the last round, where it holds any, name what kept the kinds from settling as well.
    refused(&state.functions)?;
    Err("the kinds did not settle".into())
}

/// One round of the fixpoint: the reached functions are solved over the round's facts, their calls enter their callees,
/// and the arrays' unions link. The round settles when nothing changed and the first fixpoint has joined every store.
fn settle_round(
    state: &mut Fixpoint,
    (program, bodies, entry): (&ResidualProgram, &Bodies, u32),
    round: usize,
    splits: &mut Vec<Specialized>,
) -> Result<Pass, String> {
    state
        .reach
        .observe(round, state.functions.iter().flatten().count());
    state
        .reuse
        .observe(&state.facts, LATE_WIDENING.with(std::cell::Cell::get));
    let mut out = round_out(bodies, &state.facts);
    let mut changed = solve_and_enter(state, (program, bodies, entry), round, &mut out, splits)?;
    union::link_arrays(&state.functions, &mut out.facts);
    changed |= out.facts != state.facts;
    state.facts = out.facts;
    if changed {
        return Ok(Pass::Again);
    }
    // The first fixpoint has joined every store: the rounds go on with absent fields read as `undefined`.
    if state.facts.settled {
        return Ok(Pass::Settled);
    }
    state.facts.settled = true;
    Ok(Pass::Again)
}

/// The round's solves and call entries: the reached functions are solved over the round's facts, and their calls enter
/// their callees. Past the exact rounds, a clash naming a copy the bodies lack is refused: the rounds left would settle
/// kinds it discards (`analyze`). Whether any kinds changed.
fn solve_and_enter(
    state: &mut Fixpoint,
    (program, bodies, entry): (&ResidualProgram, &Bodies, u32),
    round: usize,
    out: &mut Out,
    splits: &mut Vec<Specialized>,
) -> Result<bool, String> {
    let exact = round < EXACT_ARGUMENT_ROUNDS;
    let solved = solve_round(
        (program, bodies),
        &mut state.functions,
        &state.facts,
        out,
        &mut state.reuse,
        (splits, exact),
    )?;
    let calls = std::mem::take(&mut out.calls);
    let entered = enter_calls(
        (program, bodies, entry, &out.facts),
        &mut state.functions,
        calls,
        (splits, exact),
        &mut state.reuse,
    )?;
    if round >= EXACT_ARGUMENT_ROUNDS && bodies.lacks_copy(splits) {
        return Err("calls of a function clash: each site takes a copy".into());
    }
    Ok(solved || entered)
}

/// A round's gathered state: no calls yet, and the facts it starts from, where a copy takes the maker of the function it
/// copies (`Facts::bound`, `scopes`).
fn round_out(bodies: &Bodies, facts: &Facts) -> Out {
    let mut out = Out {
        calls: Vec::new(),
        facts: facts.clone(),
    };
    for (copy, origin) in bodies.copy_origins() {
        out.facts.parents[copy] = facts.parents[origin];
    }
    out
}

/// The analysis of a settled fixpoint: its refusals, the stdin proof, the regions its functions own, and the tagged
/// classes and closure tags its unions and sets name.
fn finish(
    program: &ResidualProgram,
    bodies: Bodies,
    entry: u32,
    mut functions: Vec<Option<FunctionKinds>>,
    facts: Facts,
) -> Result<Analysis, String> {
    refused(&functions)?;
    stdin_lines::confined(program, &bodies, &functions, &facts)?;
    regions::mark_regions(&bodies, &mut functions, &facts);
    let tagged = union::tagged(&functions, &facts);
    let closure_tags = closure_tags(&functions, &facts)?;
    Ok(Analysis {
        entry,
        bodies,
        functions,
        facts,
        tagged,
        closure_tags,
        split_fields: std::cell::Cell::new(false),
    })
}

/// The functions a solve has reached and the round that last reached a new one: the late rounds
/// (`LATE_WIDENING`) start `tier_policy::RESIDUAL_THRESHOLD_ROUNDS` past it.
#[derive(Default)]
struct Reach {
    functions: usize,
    since: usize,
}

/// Solves each reached function once, in order, over the round's `facts`: a function none of whose inputs changed
/// since its last solve takes that solve's kinds and calls (`reuse::Reuse`). Whether any solve changed its function.
fn solve_round(
    (program, bodies): (&ResidualProgram, &crate::aot::residual::bodies::Bodies),
    functions: &mut [Option<FunctionKinds>],
    facts: &crate::aot::residual::heap::Facts,
    out: &mut Out,
    reuse: &mut crate::aot::residual::reuse::Reuse,
    (splits, exact): (&mut Vec<crate::aot::residual::bodies::Specialized>, bool),
) -> Result<bool, String> {
    let mut pass: Vec<usize> = (0..functions.len())
        .filter(|at| functions[*at].is_some())
        .collect();
    let mut changed = false;
    while !pass.is_empty() {
        let first_call = out.calls.len();
        changed |= solve_pass((program, bodies), &pass, functions, facts, out, reuse)?;
        pass = reach_callees(
            functions,
            &out.calls[first_call..],
            (program, bodies, facts),
            (splits, exact),
        )?;
        changed |= !pass.is_empty();
    }
    Ok(changed)
}

/// Solves each function of `pass` once, in order (`solve_round`): whether a function's kinds changed.
fn solve_pass(
    (program, bodies): (&ResidualProgram, &Bodies),
    pass: &[usize],
    functions: &mut [Option<FunctionKinds>],
    facts: &Facts,
    out: &mut Out,
    reuse: &mut Reuse,
) -> Result<bool, String> {
    let mut changed = false;
    for &index in pass {
        let Some(current) = functions[index].as_ref() else {
            continue;
        };
        if let Some(calls) = reuse.hit(index, current) {
            out.calls.extend_from_slice(calls);
            continue;
        }
        let first = out.calls.len();
        reuse::take_reads();
        let mut solved = solve((program, bodies), index, current, functions, facts, out)?;
        let reads = reuse::take_reads();
        widen_late(&mut solved, current);
        // The solve read the signatures as they stood before its own: a change of its own is one it did not read.
        let signed = (&solved.returns, &solved.throws) != (&current.returns, &current.throws);
        reuse.keep(
            index,
            (facts, bodies.captures(index as u32)),
            &solved,
            (out.calls[first..].to_vec(), reads),
        );
        if signed {
            reuse.signature_changed(index);
        }
        changed |= solved != *current;
        functions[index] = Some(solved);
    }
    Ok(changed)
}

/// A late round widens what a function answers against its last answer, as it widens its joins: a recursion whose result
/// grows a step a round (`1 + f(tail)`) would otherwise never settle.
fn widen_late(solved: &mut FunctionKinds, current: &FunctionKinds) {
    if LATE_WIDENING.with(std::cell::Cell::get) {
        solved.returns = current.returns.join(&solved.returns);
        solved.throws = current.throws.join(&solved.throws);
    }
}

/// The functions a pass's `calls` reach that no call reached before, entered with every one of those calls: they are
/// solved in the same round, over their whole input, rather than in the next. Discovery then takes one round per pass,
/// not per call depth, and the late widening (`Reach`) starts once the reachable functions are known. An entry into an
/// unreached function records the clashes between its callers as the round's end would (`enter`), which enters every
/// call again (`enter_calls`), a join that keeps them.
fn reach_callees(
    functions: &mut [Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (
        &ResidualProgram,
        &crate::aot::residual::bodies::Bodies,
        &crate::aot::residual::heap::Facts,
    ),
    (splits, exact): (&mut Vec<crate::aot::residual::bodies::Specialized>, bool),
) -> Result<Vec<usize>, String> {
    let fresh: Vec<usize> = calls
        .iter()
        .map(|call| call.0 as usize)
        .filter(|callee| functions.get(*callee).is_some_and(Option::is_none))
        .collect();
    for call in calls
        .iter()
        .filter(|call| fresh.contains(&(call.0 as usize)))
    {
        enter(
            functions,
            call.clone(),
            (program, bodies, facts),
            splits,
            exact,
        )?;
    }
    let mut reached = fresh;
    reached.sort_unstable();
    reached.dedup();
    Ok(reached)
}

impl Reach {
    /// Notes that round `round` starts with `functions` reached, and sets whether it is a late one.
    fn observe(&mut self, round: usize, functions: usize) {
        if functions != self.functions {
            (self.functions, self.since) = (functions, round);
        }
        let late = round - self.since >= quench_runtime::vm::tier_policy::RESIDUAL_THRESHOLD_ROUNDS;
        LATE_WIDENING.with(|cell| cell.set(late));
    }
}

/// The function a CommonJS wrapper's program makes and returns as its module body
/// (`host::shared_vm::commonjs::WRAPPER_PREFIX`).
fn module_body(program: &ResidualProgram) -> Result<u32, String> {
    // An ES module's body is the program's own function.
    if program.kind == quench_runtime::bytecode::ProgramKind::Module {
        return Ok(0);
    }
    let code: Vec<WideInstruction> = program.function(0).instructions().collect();
    match code.as_slice() {
        [make, rest @ ..]
            if is_make_closure_opcode(*make)
                && rest
                    .iter()
                    .all(|i| is_load_const_opcode(*i) || is_return_opcode(*i)) =>
        {
            Ok(make.imm())
        }
        _ => Err("a program that is not one module body".into()),
    }
}

/// Every refusal of the settled `functions` at once (`FunctionKinds::refusals`), so one compile names each blocker.
fn refused(functions: &[Option<FunctionKinds>]) -> Result<(), String> {
    let refusals: Vec<&str> = functions
        .iter()
        .flatten()
        .flat_map(|kinds| kinds.refusals.iter().map(String::as_str))
        .collect();
    match refusals.is_empty() {
        true => Ok(()),
        false => Err(refusals.join("; ")),
    }
}
