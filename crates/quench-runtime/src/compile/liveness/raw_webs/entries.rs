//! The pass's entries: the raw live sets of a lowered function, and the switch of raw webs to
//! their raw op forms.

use super::*;

/// The transfers, successor table and wide live sets of `function` with no method sites: the
/// solve both entries start from. `None` where its transfers have none.
fn solve_unsited(
    function: &Function,
) -> Option<(
    Vec<(RegisterSet, RegisterSet)>,
    Successors,
    Vec<RegisterSet>,
)> {
    let no_method_sites: &[MethodSite] = &[];
    let transfers = crate::compile::liveness::transfers(function, no_method_sites, &[], &[])?;
    let successors = Successors::of_code(function);
    let live = crate::compile::liveness::solve::analyze_wide(function, &transfers, &successors);
    Some((transfers, successors, live))
}

/// The registers live before each pc of the lowered Wasm function `function` that hold raw
/// words there, which a collection must not read as `Value`s; `None` where it has no raw op.
pub(crate) fn raw_live(function: &Function) -> Option<Vec<RegisterSet>> {
    if !function
        .instructions()
        .any(|instruction| is_raw(instruction.op()))
    {
        return None;
    }
    let (transfers, successors, live) = solve_unsited(function)?;
    let neutral = |_: usize| true;
    Some(
        webs(&WebsQuery {
            function,
            successors: &successors,
            live: &live,
            transfers: &transfers,
            constant_neutral: &neutral,
            returns_wide: false,
            rewritten: true,
            compute_raw_live: true,
        })
        .raw_live,
    )
}

/// Switches each op of the Wasm function `function` whose wide web is raw to its raw form
/// (`raw_form`). `constant_neutral` and `returns_wide` are as `raw_webs`'. A function past the
/// liveness budget or the root-map width keeps every op boxed. Returns the live sets it solved,
/// which are the live sets of the function as it stands after the switch: a raw form has its
/// boxed op's transfers and control flow, so only the opcodes change. `None` where it solved none.
pub(crate) fn use_raw_forms(
    function: &mut Function,
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
) -> Option<Vec<RegisterSet>> {
    let (transfers, successors, live) = solve_unsited(function)?;
    // Only Wide roles produce a group, and only ops with a raw form can consume
    // one. Narrow arithmetic shares opcode families with wide arithmetic, so
    // use the same role classifier as the solver before allocating its graph.
    // The root map still consumes the live sets even when no rewrite is possible.
    if !function.instructions().any(|instruction| {
        raw_form(instruction.op()).is_some()
            && matches!(
                roles(instruction, constant_neutral, returns_wide, false),
                Some(Roles::Wide { .. })
            )
    }) {
        return Some(live);
    }
    let webs = webs(&WebsQuery {
        function,
        successors: &successors,
        live: &live,
        transfers: &transfers,
        constant_neutral,
        returns_wide,
        rewritten: false,
        compute_raw_live: false,
    });
    rewrite_raw_ops(function, &webs.raw_ops);
    Some(live)
}

fn rewrite_raw_ops(function: &mut Function, raw_ops: &BitSet) {
    for pc in raw_ops.iter() {
        let packed = function.code[pc];
        let op = function.instruction_at(pc).op();
        let Some(raw_op) = raw_form(op) else { continue };
        if packed.is_wide() {
            crate::bytecode::wide_entry_mut(&mut function.wide, packed).set_op(raw_op);
        } else {
            function.code[pc].set_op(raw_op);
        }
    }
}
