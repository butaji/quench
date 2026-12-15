//! A polymorphic read of a prototype's slot (`Decoded::holder_arms`) as a run of `Heap::IcGetHolder` rows, one per
//! receiver the site proved: each compares the receiver's exact shape and its prototype's, then reads the prototype's
//! slot. A hit jumps to the next instruction, a miss falls to the next arm, and the last arm's miss leaves at the read.
//! The shapes and slots are the site's edge facts, laid out as the rows' holes: no cache entry is read at run time.

use super::*;
use crate::compiled::Refusal;

/// The parts of an arm: its `Heap::IcGetHolder` row and the jump past the read to the next instruction.
const PARTS_PER_ARM: usize = 2;

/// The run of `decoded`'s arms (`HolderArms`) as rows of `row`'s stencil, with the receiver and destination in `object`
/// (hole 0, as an inline-cache get's) and `upper` (hole 1): `None` where the read has no arms.
pub(super) fn holder_run(
    decoded: &Decoded,
    stencil: &'static Stencil,
    pc: u32,
    object: u64,
) -> Result<Option<Planned>, Refusal> {
    let Some(arms) = decoded.holder_arms.as_ref().map(HolderArms::as_slice) else {
        return Ok(None);
    };
    let upper = quench_runtime::value::NarrowLayout::upper_words() as u64;
    let mut parts = Vec::with_capacity(PARTS_PER_ARM * arms.len());
    for (index, arm) in arms.iter().enumerate() {
        let last = index + 1 == arms.len();
        let holes = padded_holes([
            object,
            upper,
            u64::from(arm.shape),
            u64::from(arm.holder),
            arm.offset,
        ]);
        let mut row = Planned::single(stencil, holes, None, last.then_some(pc));
        if !last {
            row.exits = vec![HoleKind::Ahead(PARTS_PER_ARM)];
        }
        parts.push(row);
        if !last {
            parts.push(super::steps::branches::jump_to(pc + 1)?);
        }
    }
    let mut parts = parts.into_iter();
    let mut first = parts.next().ok_or(Refusal::NoPlan(None))?;
    first.post = parts.collect();
    Ok(Some(first))
}
