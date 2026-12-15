//! The proofs' fixpoint over the rows, from the entry seed, and the entry of a region's proof.

use super::*;

/// Marks each reached row whose receiver every path proves a direct object (`Decoded::proven`), and
/// each row a proof the body established reaches (`Decoded::relies`), which the code must not be resumed at.
/// `entry` holds the registers the entry proves plain direct objects and the function never writes
/// (`declared::exact_objects`): they are proved at every row, from the entry on, and a resume stub
/// re-establishes them with the declared entry rows. `shaped` holds the class-typed receivers the entry checked for
/// exact shape and prototype link (`declared::class_prototypes`): a held read of one becomes a constant load on every
/// path where no row since may change the shape (`may_reshape`). `layouts` holds the layout of each receiver whose entry
/// proved one, the class-typed (`ClassProto::layout`) and the loop-invariant (`ShapeProto::layout`), which a call key carries
/// to the callee (`keys::exact_shape`). A proven access whose site expects that layout is `Decoded::flat`, with no compare
/// beyond the entry's. Each proven store the run-level stores test admits, with no
/// call since the entry, is marked `Decoded::admitted`; a store a call cleared the test for re-reads the word (`Decoded::recheck`)
/// where a proven store follows it before the next such clear.
#[allow(clippy::too_many_arguments)]
pub fn prove(
    span: &Span,
    rows: &mut [Decoded],
    reached: &Bits,
    entry: &[Register],
    shaped: &[Register],
    loops: &[Register],
    layouts: &[(Register, quench_edge::LayoutId)],
    exact: &[(Register, ExactShape)],
) -> ReturnFact {
    let count = rows.len();
    // `None`: no path reaches the row yet (the top of the meet).
    let mut before: Vec<Option<Proved>> = vec![None; count];
    if count == 0 {
        return ReturnFact::forget(Forget::Unreached);
    }
    // The entry tests the run's stores (`Heap::Stores`) wherever a row is admitted, so the seed holds it.
    before[0] = Some(Proved {
        objects: entry.to_vec(),
        shapes: shaped.to_vec(),
        loop_held: loops.to_vec(),
        layouts: layouts
            .iter()
            .map(|&(register, layout)| (register, LayoutSet::one(layout)))
            .collect(),
        stores: true,
        ..Proved::default()
    });
    propagate(rows, span, &mut before);
    let returns = returns::fact(rows, reached, &before, exact);
    settle(rows, span, reached, &mut before, exact);
    returns
}

/// Propagates the proofs of the rows from the row at `before[0]`, to a fixpoint: each row's `before` is the
/// meet of its predecessors' outs, and a row whose `before` moves is queued again.
pub(super) fn propagate(rows: &[Decoded], span: &Span, before: &mut [Option<Proved>]) {
    let count = rows.len();
    let mut pending = vec![0];
    while let Some(k) = pending.pop() {
        let Some(held) = before[k].clone() else {
            continue;
        };
        let out = after(&rows[k], &held);
        for next in rows[k].successors(k, count, span) {
            let Next::Row(next) = next else { continue };
            // The first row is the region's entry, where the entry seed holds. A back edge into it joins like any
            // other edge: a row since may have reshaped a class-typed receiver the seed proved (`may_reshape`), and
            // the seed's shape is then no longer held on the next iteration.
            let joined = match &before[next] {
                None => out.clone(),
                Some(known) => meet(known, &out),
            };
            if before[next].as_ref() != Some(&joined) {
                before[next] = Some(joined);
                pending.push(next);
            }
        }
    }
}

