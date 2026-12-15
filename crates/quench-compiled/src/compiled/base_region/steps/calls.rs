//! The planned chain of a call step: its spills, its direct or helper row, its reloads, and the note of its choice.

use super::*;

/// The chain of the call `shape` names at row `pc`: spills, the direct row where the site's target
/// is stable, the helper row, reloads. The direct row's record is the row's `owned`. A plain call's
/// helper is the ending's (`Ending::call_helper`), another form's its own (`CallForm::helper`).
pub(super) fn plan_call(
    layout: &Layout,
    shape: CallShape,
    pc: u32,
    key: ArgFacts,
    helpers: LaneHelpers,
) -> Result<Planned, Refusal> {
    // The kinds the call's arguments were observed to hold join its key, so a keyed callee drops the tests they settle.
    let key = key.with_seen(quench_rows::specialization::observed_args(layout.observed(pc)));
    let helper = call_helper_address(layout, shape, helpers)?;
    let (spills, reloads) = (
        layout.spills(pc),
        if shape.returning {
            Vec::new()
        } else {
            layout.spills(pc + 1)
        },
    );
    let (read, chain) = method_reads(layout, shape)?;
    let direct = keyed_calls::choose(layout.keyed, layout.callees(shape.call_pc), key);
    let plan = CallPlan {
        shape,
        direct: &direct,
        helper,
        spills: &spills,
        reloads: &reloads,
        proven_args: proven_call_args(layout, shape, pc),
        read,
        chain,
        builtin: layout.builtin(shape.call_pc),
    };
    let chain = call_plan::plan_call(&plan)?;
    finish_call(layout, shape, helpers, chain, spills.len())
}

/// The planned chain of a call, with its image records named and its choice noted, as the row's `Planned`.
fn finish_call(
    layout: &Layout,
    shape: CallShape,
    helpers: LaneHelpers,
    chain: CallChain,
    spill_count: usize,
) -> Result<Planned, Refusal> {
    let CallChain {
        mut parts,
        records: record,
        choice,
    } = chain;
    name_image_records(layout, shape, helpers, &mut parts, &record);
    note_call(choice);
    #[cfg(feature = "test-support")]
    if choice == Choice::Direct {
        super::note_fast(shape.op);
    }
    chained(parts, spill_count, record)
}

/// Notes a planned call: its direct or helper row in the totals.
fn note_call(choice: Choice) {
    note(|totals, _| {
        if choice == Choice::Direct {
            totals.direct_calls += 1
        } else {
            totals.helper_calls += 1
        }
    });
}
