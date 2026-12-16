//! A polymorphic named read (`Decoded::arms`) as a run of rows, one per receiver the site proved (`ReadArm`): each
//! compares the receiver's exact shape (and a slot holder's, or a folded read's prototype link), then reads the
//! receiver's own slot, its prototype's, or writes the value its holder held. A hit jumps to the next instruction, a
//! miss falls to the next arm, and the last arm's miss leaves at the read. The shapes and slots are the site's edge
//! facts, laid out as the rows' holes: no cache entry is read at run time.

use super::*;
use crate::compiled::Refusal;

/// The parts of an arm: its row and the jump past the read to the next instruction.
const PARTS_PER_ARM: usize = 2;

/// The holes of `arm`'s row, with the receiver and destination in `object` (hole 0, as an inline-cache get's) and the
/// narrow upper words in `upper` (hole 1) where the row reads a slot.
fn arm_holes(arm: ReadArm, object: u64, upper: u64) -> [u64; HOLES] {
    padded_holes(match arm {
        ReadArm::Own { shape, offset } => [object, upper, u64::from(shape), offset, 0],
        ReadArm::Holder {
            shape,
            holder,
            offset,
        } => [object, upper, u64::from(shape), u64::from(holder), offset],
        ReadArm::Folded { folded, value } => [object, folded.word(), value, 0, 0],
    })
}

/// The run of `decoded`'s arms (`ReadArms`) as rows of `row`'s places, each of its arm's heap (`ReadArm::heap`), with
/// the receiver and destination in `object`: `None` where the read has no arms.
pub(super) fn read_run(
    decoded: &Decoded,
    row: HeapRow,
    pc: u32,
    object: u64,
) -> Result<Option<Planned>, Refusal> {
    let Some(arms) = decoded.arms.as_ref().map(ReadArms::as_slice) else {
        return Ok(None);
    };
    let upper = quench_runtime::value::narrow_upper_words() as u64;
    let mut parts = Vec::with_capacity(PARTS_PER_ARM * arms.len());
    for (index, arm) in arms.iter().enumerate() {
        let last = index + 1 == arms.len();
        let stencil = base_rows::stencil(HeapRow {
            heap: arm.heap(),
            ..row
        })?;
        let mut planned = Planned::single(
            stencil,
            arm_holes(*arm, object, upper),
            None,
            last.then_some(pc),
        );
        if !last {
            planned.exits = vec![HoleKind::Ahead(PARTS_PER_ARM)];
        }
        parts.push(planned);
        if !last {
            parts.push(super::steps::branches::jump_to(pc + 1)?);
        }
    }
    let mut parts = parts.into_iter();
    let mut first = parts.next().ok_or(Refusal::NoPlan(None))?;
    first.post = parts.collect();
    Ok(Some(first))
}
