//! Per-row facts from the fixpoint: flat layouts, and each reached row's proofs.

use super::*;
use super::keys::{frame_facts, object_fact};
use super::witness::{ShapeWitness, constant_read};

/// A hint can name packed storage too. Only a proof that every reaching
/// layout has the cached shape and a wide arena run permits an unchecked load.
pub(super) fn flat_layouts(row: &Decoded, layouts: LayoutSet) -> bool {
    row.ic.is_some_and(|entry| {
        layouts.iter().all(|layout| {
            form_of_layout(layout) == Form::Arena && layout_shape(layout) == entry.shape
        })
    })
}

/// Each reached row's proofs, from the `before` of the fixpoint: its receiver, its re-read (`Decoded::recheck`), its
/// admission, and the constant reads the shapes settle.
pub(super) fn settle(
    rows: &mut [Decoded],
    span: &Span,
    reached: &BitSet,
    before: &mut [Option<Proved>],
    exact: &[(Register, ExactShape)],
) {
    let rechecked = rechecks(rows, span, before);
    for (k, row) in rows.iter_mut().enumerate() {
        let held = before[k].take().unwrap_or_default();
        if !reached.contains(k) {
            continue;
        }
        row.leave = Some(frame_facts(&held, exact));
        row.relies = !held.established.is_empty() || !held.booleans.is_empty();
        specialize_truth(row, &held);
        row.proven = receiver(row).is_some_and(|register| held.holds(register));
        row.flat = row.proven
            && receiver(row)
                .is_some_and(|register| held.layout(register).is_some_and(|layouts| flat_layouts(row, layouts)));
        row.recheck = rechecked.contains(k);
        if let Some(Step::Call(shape)) = row.step {
            row.arg_facts = ArgFacts::of_call(shape.window.raw(), shape.argc, |raw| {
                object_fact(&held, exact, Register::from_raw(raw))
                    .map_or(ArgFact::forget(Forget::Unproved), arg_facts::direct_object)
            });
        }
        row.admitted =
            row.proven && matches!(row.heap, Some(Heap::SiteStore)) && (held.stores || row.recheck);
        if row.class_read {
            constant_class_read(row, &held, exact);
        }
    }
}

/// Both language truth rules agree on booleans. Reuse the strict comparison
/// row with the opposite polarity so its mismatch takes the original edge.
fn specialize_truth(row: &mut Decoded, held: &Proved) {
    let taken = match row.kind {
        Kind::JumpTrue | Kind::JumpTrueNullishOrFalse => true,
        Kind::JumpFalse | Kind::JumpFalseNullishOrFalse => false,
        _ => return,
    };
    if let Some(Source::Register(src)) = row.a
        && held.booleans.contains(&src)
    {
        row.kind = boolean_mismatch(!taken);
    }
}

/// Folds a class read of a receiver whose shape is proved into a constant read of that shape (`constant_read`).
fn constant_class_read(row: &mut Decoded, held: &Proved, exact: &[(Register, ExactShape)]) {
    let Some(register) = row.a.and_then(register_of) else {
        return;
    };
    let proven = held.shapes.contains(&register).then(|| held.root(register));
    let shape = proven.and_then(|root| exact.iter().find(|(at, _)| *at == root).map(|(_, fact)| fact.shape));
    if let ShapeWitness::Proved(shape) = ShapeWitness::of(shape) {
        constant_read(row, shape);
    }
}

