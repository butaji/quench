//! The pass's entries: the raw live sets of a lowered function, and the switch of raw webs to
//! their raw op forms.

use super::*;

/// A lowered function's transfers, successor table and live sets, the solve both entries start from.
struct Solved {
    transfers: Vec<(RegisterSet, RegisterSet)>,
    successors: Successors,
    live: Vec<RegisterSet>,
}

/// `function` solved: `None` past the liveness budget.
fn solved(function: &Function) -> Option<Solved> {
    let no_method_sites: &[MethodSite] = &[];
    let transfers = crate::compile::liveness::transfers(function, no_method_sites, &[], &[])?;
    let successors = Successors::of_code(function);
    let live = crate::compile::liveness::solve::analyze_wide(function, &transfers, &successors);
    Some(Solved {
        transfers,
        successors,
        live,
    })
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
    let Solved {
        transfers,
        successors,
        live,
    } = solved(function)?;
    Some(
        webs(
            function,
            &successors,
            &live,
            &transfers,
            &|_| true,
            false,
            true,
        )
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
    let Solved {
        transfers,
        successors,
        live,
    } = solved(function)?;
    let webs = raw_webs(
        function,
        &successors,
        &live,
        &transfers,
        constant_neutral,
        returns_wide,
    );
    for pc in webs.raw_ops.iter() {
        let packed = function.code[pc];
        let op = function.instruction_at(pc).op();
        let Some(raw_op) = raw_form(op) else { continue };
        if packed.is_wide() {
            crate::bytecode::wide_entry_mut(&mut function.wide, packed).set_op(raw_op);
        } else {
            function.code[pc].set_op(raw_op);
        }
    }
    Some(live)
}
