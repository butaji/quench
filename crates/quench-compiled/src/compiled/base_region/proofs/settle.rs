//! Per-row facts from the fixpoint: flat layouts, and each reached row's proofs.

use super::*;
use super::keys::{frame_facts, object_fact};
use super::witness::{ShapeWitness, constant_read};

/// Whether every layout of `layouts`, the layouts `row`'s receiver is proved of, places the read where the flat read expects:
/// the site's own layout hint where it has one (`Decoded::formed`), else arena layouts of the row's exact shape. The shape is
/// the low half of the inline-cache hole (`decode::fields::ic_hole`), and an arena layout of that shape reads the field at the
/// hole's offset, so the set is flat as one; a member in another storage form or of another shape keeps the compare.
pub(super) fn flat_layouts(row: &Decoded, layouts: LayoutSet) -> bool {
    layouts.iter().all(|layout| match row.formed {
        Some(formed) => layout.raw() == formed,
        None => {
            form_of_layout(layout) == Form::Arena
                && row.ic.is_some_and(|hole| layout_shape(layout) == quench_edge::ShapeId::from_raw(hole as u32))
        }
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
        row.relies = !held.established.is_empty();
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

