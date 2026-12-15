//! The argument keys a call's proofs name (`ArgFacts::of_call`): a direct object a row's proofs hold, with the exact shape,
//! prototype link and layout they hold it at.

use super::*;

/// The exact shape `register` holds at a row `held` proves: the shape and link of a class-typed receiver (`Proved::shapes`,
/// the link only where it holds), or the shape of a loop receiver (`Proved::loop_held`), with the layout `held` proves of it
/// (`Proved::layout`). `exact` names the shape the entry checked for each receiver.
pub(super) fn exact_shape(
    held: &Proved,
    exact: &[(Register, ExactShape)],
    register: Register,
) -> Option<ExactShape> {
    let root = held.root(register);
    let linked = held.shapes.contains(&root);
    if !linked && !held.loop_held.contains(&root) {
        return None;
    }
    let (_, shape) = exact.iter().find(|(checked, _)| *checked == root)?;
    Some(ExactShape {
        link: shape.link.filter(|_| linked),
        layout: held.layout(root).and_then(LayoutSet::single),
        ..*shape
    })
}

/// The object proof of `register` a call's argument key takes (`ArgFacts::of_call`): a direct object `held` holds, with the
/// exact shape `exact_shape` gives it.
pub(super) fn object_fact(
    held: &Proved,
    exact: &[(Register, ExactShape)],
    register: Register,
) -> Option<Option<ExactShape>> {
    held.holds(register)
        .then(|| exact_shape(held, exact, register))
}
