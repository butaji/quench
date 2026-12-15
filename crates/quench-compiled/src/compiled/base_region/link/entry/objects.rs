//! The entry tests of a body's object receivers: the prototype, shape and stores checks its
//! declared entry guards make, each dropped where the key's facts already guarantee it.
use super::*;
use crate::compiled::Refusal;
use crate::compiled::base_region::arg_facts::{ArgFacts, ExactShape};
use crate::compiled::base_region::declared::EntryGuard;
use quench_edge::{LayoutId, ShapeId};
use quench_rows::guard::{Assumes, Shape, Unassumed};

/// The declared guards of the body's parameters, then the prototype checks and the shape checks of its argument receivers
/// (the receivers that are no argument are `loop_shape_rows`'). `key` drops each test its arguments' facts guarantee
/// (`ArgFacts::guarantees_languages`, `ArgFacts::guarantees_shape`).
pub(super) fn guard_object_rows(layout: &Layout, key: &ArgFacts) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    for EntryGuard {
        register,
        languages,
        param,
    } in &layout.guards
    {
        if key.guarantees_languages(*param, *languages) {
            continue;
        }
        rows.push(object_row(
            Heap::Declared,
            [frame_slot(*register), u64::from(*languages), 0],
        )?);
    }
    // The entry is where the body's shapes are first checked: no guard before it assumes one, so its tokens are minted here.
    let entry = Assumes::NONE;
    rows.extend(prototype_rows(layout, key)?);
    for proto in layout.shapes.iter().filter(|proto| proto.param.is_some()) {
        let wanted = ExactShape {
            shape: proto.shape,
            link: None,
            layout: proto.layout,
        };
        if guaranteed(key, proto.param, wanted) {
            continue;
        }
        let (heap, compared) = shape_check(proto.shape, proto.layout);
        rows.push(shape_row(
            heap,
            [frame_slot(proto.register), compared, 0],
            entry.check::<Shape>(),
        )?);
    }
    Ok(rows)
}

/// The heap check of a shape, and the word it compares: a flat receiver (one with a layout) is checked by its layout id,
/// which names the shape and the flat form too (`guard::shape`); any other by its shape id.
fn shape_check(shape: ShapeId, layout: Option<LayoutId>) -> (Heap, u64) {
    match layout {
        Some(layout) => (Heap::ShapeFlat, u64::from(layout.raw())),
        None => (Heap::Shape, u64::from(shape.raw())),
    }
}

/// Whether the key guarantees the parameter `param` (where a receiver is one) has the `wanted` exact shape.
fn guaranteed(key: &ArgFacts, param: Option<usize>, wanted: ExactShape) -> bool {
    param.is_some_and(|k| key.guarantees_shape(k, wanted))
}

/// The entry rows of the class-typed receivers: each prototype check (`Heap::Prototype`), then the flat form check
/// (`Heap::ShapeFlat`) of an instance the observation found flat (`ClassProto::layout`), which the proofs seed as flat. `key`
/// drops each check its argument's facts guarantee.
fn prototype_rows(layout: &Layout, key: &ArgFacts) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    for proto in &layout.prototypes {
        let offset = frame_slot(proto.register);
        let param = Some(proto.param);
        let linked = ExactShape {
            shape: proto.shape,
            link: Some(proto.link),
            layout: None,
        };
        if !guaranteed(key, param, linked) {
            let receiver =
                u64::from(proto.shape.raw()) | (u64::from(proto.link) << numeric::site_bits::HELD_LINK_AT);
            rows.push(shape_row(
                Heap::Prototype,
                [offset, receiver, 0],
                Assumes::NONE.check::<Shape>(),
            )?);
        }
        if let Some(form) = proto.layout {
            let flat = ExactShape {
                shape: proto.shape,
                link: None,
                layout: Some(form),
            };
            if !guaranteed(key, param, flat) {
                rows.push(shape_row(
                    Heap::ShapeFlat,
                    [offset, u64::from(form.raw()), 0],
                    Assumes::NONE.check::<Shape>(),
                )?);
            }
        }
    }
    Ok(rows)
}

/// The entry shape checks of the loop receivers (`Heap::Shape`, `Heap::ShapeFlat`): the receivers that are no argument
/// (`ShapeProto::param`); an argument's shape is seeded only where its caller guarantees it (`declared::shape_protos`).
pub(super) fn loop_shape_rows(layout: &Layout) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    // The entry is where the body's shapes are first checked: no guard before it assumes one, so its tokens are minted here.
    let entry = Assumes::NONE;
    for proto in layout.shapes.iter().filter(|proto| proto.param.is_none()) {
        let (heap, compared) = shape_check(proto.shape, proto.layout);
        rows.push(shape_row(
            heap,
            [frame_slot(proto.register), compared, 0],
            entry.check::<Shape>(),
        )?);
    }
    Ok(rows)
}

/// The entry row of a shape check (`Heap::Shape`, `Heap::ShapeFlat`): `object_row` of the heap, which only
/// an unassumed shape's token lets a row test (`Assumes::check`), so a check of a shape a residual assumes does not type.
fn shape_row<const N: usize>(
    heap: Heap,
    holes: [u64; N],
    _shape: Unassumed<Shape>,
) -> Result<EntryRow, Refusal> {
    object_row(heap, holes)
}

/// The stores word the body's entry tests, when its stores are admitted, then the captured identities it tests.
pub(super) fn stores_identity_rows(layout: &Layout) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    if layout.stores {
        rows.push(object_row(Heap::Stores, [0, 0, 0])?);
    }
    for (slot, callee) in &layout.identities {
        rows.push(object_row(
            Heap::CaptureIdentity,
            [u64::from(*slot), u64::from(*slot) * SLOT, *callee],
        )?);
    }
    Ok(rows)
}

/// A declared object test's entry row: a heap row of `heap` over its memory holes `holes`, which leaves to the failed entry.
fn object_row<const N: usize>(heap: Heap, holes: [u64; N]) -> Result<EntryRow, Refusal> {
    let row = HeapRow {
        heap,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    Ok(EntryRow {
        stencil: base_rows::stencil(row).map_err(|_| Refusal::Unlowered(None))?,
        holes: padded_holes(holes),
        declared: true,
        number: None,
        int32: None,
        unbox: None,
    })
}
