//! A class receiver's held read, settled by the shape its receiver's proof holds (`settle`): the witness that the shape
//! check is emitted or not, and the constant load the proven read becomes.

use super::*;

/// A receiver's shape at a site, as the proofs settle it: `Proved` where the residual assumes the shape (`Proved::shapes`),
/// so the held read's shape check is not emitted; `Unproved` where nothing assumes it, so the check is emitted with the
/// token `Assumes::check` mints.
pub(super) enum ShapeWitness {
    Proved(Assumes<Cons<Shape, Nil>>),
    Unproved(Assumes<Nil>),
}

impl ShapeWitness {
    /// The witness of the exact shape a producer proved for the receiver (`None`: no shape proven).
    pub(super) fn of(proven: Option<quench_edge::ShapeId>) -> Self {
        match proven.and_then(|shape| Assumes::NONE.produced::<Shape>(SiteFact::Shape(shape.raw()))) {
            Some(assumes) => Self::Proved(assumes),
            None => Self::Unproved(Assumes::NONE),
        }
    }
}

/// A class receiver's held read whose shape and link hold at the row (`Proved::shapes`): the prototype's value as a
/// constant load of its tagged word. The residual assumes the shape there (`Assumes<Cons<Shape, Nil>>`), so the held
/// read's shape check (`Assumes::check`, which the held read needs `Lacks<Shape>` for) is not emitted. A Number value keeps
/// the held read, a constant Number being no tagged word a row writes as it is.
pub(super) fn constant_read(row: &mut Decoded, _shape: Assumes<Cons<Shape, Nil>>) {
    if Value::from_bits(row.hole).as_number().is_some() {
        return;
    }
    let value = std::mem::take(&mut row.hole);
    row.heap = None;
    row.kind = Kind::Move;
    row.a = Some(Source::Value(value));
    row.class_read = false;
}
