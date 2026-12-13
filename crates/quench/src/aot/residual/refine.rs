//! The refinements of a program's first solve (`kinds::analyze`): copies of callees specialized to the constants their
//! sites pass (`constant_copies`), capture reads of constants folded (`folded`), and calls unfolded (`splice`). Each
//! re-solves the program over the bodies it makes, so where two refine the same solve, one solve does both.
use super::bodies::Specialized;
use super::kinds::Analysis;
use quench_runtime::ResidualProgram;

/// What the first solve settled (`kinds::analyze`): its callee copies, the `for-in`s it unrolls (`enumerate`) and the
/// literal defaults it holds dead (`overwritten`). A refinement keeps all three.
type Proofs<'a> = (
    &'a [Specialized],
    &'a [super::enumerate::Enumeration],
    &'a [super::overwritten::Overwritten],
);

/// `first` refined: solved with its constant copies (`with_constant_copies`), its capture reads of constants folded
/// (`Bodies::folded`), and its calls unfolded (`unfolded`). Where the copies solve, their solve unfolds the calls
/// too, so the unfolding needs no solve of its own.
pub(super) fn refined(program: &mut ResidualProgram, proofs: Proofs, first: Analysis) -> Analysis {
    let copied = with_constant_copies(program, proofs, &first);
    let unfold = copied.is_none();
    let first = copied.unwrap_or(first);
    let solved = match super::bodies::Bodies::folded(program, &first) {
        Some(bodies) => super::folded::analysis(program, first, bodies),
        None => first,
    };
    if unfold {
        unfolded(program, solved)
    } else {
        solved
    }
}

/// `first` solved again with the copies its sites that pass constants take (`constant_copies`), beside `clones`, and
/// with the calls `first` names unfolded (`splice::unfolded_into`); `None` where no site takes a copy, the copies pass
/// `kinds::MOST_COPIES`, or the program with them does not solve.
fn with_constant_copies(
    program: &mut ResidualProgram,
    (clones, enumerations, overwrites): Proofs,
    first: &Analysis,
) -> Option<Analysis> {
    let splits = super::constant_copies::splits(program, first);
    let all: Vec<_> = clones.iter().chain(&splits).copied().collect();
    if splits.is_empty()
        || super::bodies::copies_of(&all).len() > super::kinds::MOST_COPIES
        || first.facts.run.exhausted()
    {
        return None;
    }
    let bodies = super::bodies::Bodies::of(program, &all)
        .split_folded(program)
        .unrolled(program)
        .enumerated(program, enumerations);
    let (bodies, _) = super::splice::unfolded_into(bodies, program, first);
    super::kinds::analyze_bodies(
        program,
        bodies.overwriting(overwrites),
        &mut Vec::new(),
        &first.facts.run,
    )
    .ok()
}

/// `solved`, with its calls unfolded (`splice::unfolded`) and the spliced bodies solved again; `solved` where no call
/// unfolds or the spliced bodies do not solve.
fn unfolded(program: &ResidualProgram, solved: Analysis) -> Analysis {
    let Some(bodies) = super::splice::unfolded(program, &solved) else {
        return solved;
    };
    // An unfolding is optional: its solve takes a budget of its own, over the bodies it solves, rather than what the
    // rounds before it left. Spent by them, it failed and dropped every unfold (deltablue at a 26-bytecode inline
    // bound: 0.64x the iterations, its accessors called again in its hottest loop).
    let run = solved.facts.run.clone();
    run.fund(
        (0..bodies.count() as u32)
            .map(|f| bodies.code(f).len())
            .sum(),
    );
    super::kinds::analyze_bodies(program, bodies, &mut Vec::new(), &run).unwrap_or(solved)
}
