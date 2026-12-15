//! The prototype-held chain reads of a method call (`chain_reads`) and its site read (`method_read`).

use super::*;
use crate::compiled::Refusal;
use quench_rows::guard::{Shape, Unassumed};

/// The prototype-held entries of a method site (`Known::reads`): each load that one holder value a `folded_read` takes,
/// as a Held row over the receiver (`Heap::Held`: the receiver's exact shape and prototype link, then the value the holder
/// held at compile time, into `scratch`). The holder is listed in `Layout::holders`, so a change of its values retires the
/// body; a call's direct row compares the value by identity. Empty where the receiver is not framed, or the site records none.
/// `_shape` is the unassumed token of the Held row's shape check: a call's receiver is no proved row, so the caller mints it.
pub fn chain_reads(
    layout: &Layout,
    receiver: Register,
    cache: u16,
    scratch: Register,
    _shape: Unassumed<Shape>,
) -> Result<Vec<ChainRead>, Refusal> {
    let Some(reads) = layout.reads else {
        return Ok(Vec::new());
    };
    if layout.homes.place(receiver) != Place::Mem {
        return Ok(Vec::new());
    }
    let row = HeapRow {
        heap: Heap::Held,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    reads(cache)
        .into_iter()
        .map(|load| chain_read(load, receiver, scratch, row))
        .filter_map(Result::transpose)
        .take(crate::compiled::tier_policy::POLYMORPHISM)
        .collect()
}

/// The chain read one native field load answers for a method call's receiver, where the load names a
/// holder and an inherited value of a chain (`chain_reads`). A load that names none is no entry (`None`);
/// a stencil the library lacks refuses the region.
fn chain_read(
    load: NativeFieldLoad,
    receiver: Register,
    scratch: Register,
    row: HeapRow,
) -> Result<Option<ChainRead>, Refusal> {
    let (Some(holder), Some(inherited)) = (load.holder, load.inherited) else {
        return Ok(None);
    };
    let ([(link, value)], Some(chain)) = (inherited.values(), inherited.chains().next()) else {
        return Ok(None);
    };
    let Some(shape) = load.shape().filter(|_| !load.function_shape) else {
        return Ok(None);
    };
    let folded = Folded {
        shape,
        link: *link,
        holder,
        depth: chain.depth,
    };
    let object = (u64::from(scratch.raw()) * SLOT)
        | ((u64::from(receiver.raw()) * SLOT) << numeric::site_bits::SITE_OBJECT_AT);
    let holes = padded_holes([object, folded.word(), value.to_bits(), 0, 0]);
    Ok(Some(ChainRead {
        callee: value.to_bits(),
        holder,
        stencil: base_rows::stencil(row)?,
        holes,
    }))
}

/// The site read of a method call's callee (`call_plan::Method`): the field cache entry `cache` answers for the
/// receiver register `receiver`, written to the frame slot of `scratch`, where the call's direct row checks it. A miss
/// leaves with nothing written (`Exit::At` the call), so the interpreter runs the call instruction again.
pub fn method_read(
    receiver: Register,
    cache: u16,
    scratch: Register,
) -> Result<(&'static Stencil, [u64; HOLES]), Refusal> {
    let row = HeapRow {
        heap: Heap::Site,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    let (dst_hole, a_hole) = (u64::from(scratch.raw()) * SLOT, u64::from(receiver.raw()) * SLOT);
    let object = dst_hole | a_hole << numeric::site_bits::SITE_OBJECT_AT;
    let upper = quench_runtime::value::NarrowLayout::upper_words() as u64;
    let entry = super::decode::site_read_row(receiver, cache, scratch).hole;
    Ok((
        base_rows::stencil(row)?,
        padded_holes([object, upper, entry, 0, 0]),
    ))
}
