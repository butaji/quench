//! A polymorphic named read (`Decoded::arms`) as a run of rows, one per receiver the site proved (`ReadArm`): each
//! compares the receiver's exact shape (and a slot holder's, or a folded read's prototype link), then reads the
//! receiver's own slot, its prototype's, or writes the value its holder held. A hit jumps to the next instruction, a
//! miss falls to the next arm, and the last arm's miss leaves at the read. The shapes and slots are the site's edge
//! facts, laid out as the rows' holes: no cache entry is read at run time.

use super::*;
use crate::compiled::Refusal;

/// The parts of an arm: its row and the jump past the read to the next instruction.
const PARTS_PER_ARM: usize = 2;

/// Every arm reads from the same frame. Its facts determine the hole layout.
fn arm_holes(arm: ReadArm, frame: ReadFrame, upper: u64) -> [u64; HOLES] {
    match arm {
        ReadArm::Own(entry) => frame.bind(entry.read_operands(upper)),
        ReadArm::Holder { shape, holder, offset } => {
            frame.bind([upper, u64::from(shape), u64::from(holder), offset])
        }
        ReadArm::Folded { folded, value } => frame.bind([folded.word(), value]),
    }
}

/// The run of `decoded`'s arms (`ReadArms`) as rows of `row`'s places, each of its arm's heap (`ReadArm::heap`), with
/// the receiver and destination in `frame`: `None` where the read has no arms.
pub(super) fn read_run(
    decoded: &Decoded,
    row: HeapRow,
    pc: u32,
    frame: ReadFrame,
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
            arm_holes(*arm, frame, upper),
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
