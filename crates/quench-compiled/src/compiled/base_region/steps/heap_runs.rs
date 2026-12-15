//! The heap rows of a planned fast arm: the `typeof` move a number's name takes, and the run of a fast
//! heap row with its slow arm behind it (`plan_fast`). Planning only, never the lane's execution.

use super::*;
use crate::compiled::Refusal;

/// The operands of a fast heap row: the read, the destination (the frame slot or the append's base) and
/// the second operand, each with its hole.
pub(super) fn fast_operands(
    decoded: &Decoded,
    layout: &Layout,
    fast: Heap,
) -> ((Place, u64), (Place, u64), (Place, u64)) {
    let homes = &layout.homes;
    let slot = if fast == Heap::Append {
        decoded.base
    } else {
        decoded.dst
    };
    (
        operand(homes, decoded.a),
        operand(homes, slot.map(Source::Register)),
        operand(homes, decoded.b),
    )
}

/// The heap row of a fast arm over its operands, with its holes.
pub(super) fn fast_row(
    decoded: &Decoded,
    layout: &Layout,
    fast: Heap,
    operands: ((Place, u64), (Place, u64), (Place, u64)),
) -> (HeapRow, [u64; HOLES]) {
    let ((read, read_hole), (written, written_hole), (second, second_hole)) = operands;
    let row = HeapRow {
        heap: fast,
        dst: written,
        a: read,
        b: second,
        entry: false,
    };
    let holes = heap_holes(
        decoded,
        &layout.homes,
        fast,
        false,
        [written_hole, read_hole, second_hole],
    );
    (row, holes)
}

/// The `typeof` arm of a fast heap run: a number's `typeof` is a move of its name word.
pub(super) fn number_typeof_plan(
    decoded: &Decoded,
    fast: Heap,
    layout: &Layout,
    pc: u32,
    read: Place,
    helpers: LaneHelpers,
) -> Option<Result<Planned, Refusal>> {
    let word = number_typeof(fast, decoded.hole).filter(|_| holds_number(read))?;
    Some(plan(
        &Decoded::number(
            Kind::Move,
            decoded.dst,
            Some(Source::Value(word)),
            None,
            None,
        ),
        layout,
        pc,
        (true, Variant::Generic),
        helpers,
    ))
}

/// The run of a fast heap row, with the slow arm laid out behind it when there is one.
pub(super) fn fast_heap_run(
    decoded: &Decoded,
    row: HeapRow,
    holes: [u64; HOLES],
    pc: u32,
    slow: Option<Planned>,
) -> Result<Planned, Refusal> {
    let behind_parts = slow
        .as_ref()
        .map_or(0, |slow| 1 + slow.pre.len() + slow.post.len());
    let mut run = Planned::single(
        base_rows::stencil(row)?,
        holes,
        None,
        slow.is_none().then_some(pc),
    );
    run.branch = Some(if decoded.completes {
        Branch::Part(1 + behind_parts)
    } else {
        Branch::Pc(pc + 1)
    });
    Ok(match slow {
        Some(slow) => {
            run.exits = vec![HoleKind::Ahead(1)];
            behind(run, slow)
        }
        None => run,
    })
}
