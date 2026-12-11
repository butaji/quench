//! The number rows of a plan whose operands the int32 proof holds.

use super::*;

/// The number row of a plan whose operands the int32 proof holds, when the library holds a row for
/// them. A frame slot the proof holds reads as the int32 its low bits hold, with no tag test
/// (`proven_int_operands`); a kind whose library holds no MemInt row for that operand keeps the tested read.
pub(super) fn proven_int_row(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    (general, variant, helpers): (bool, Variant, LaneHelpers),
    [(dst, dst_hole), (a, a_hole), (b, b_hole)]: [(Place, u64); 3],
) -> Option<Planned> {
    let proven_a = proven_int_place(a, decoded.int_a);
    let proven_b = proven_int_place(b, decoded.int_b);
    if (proven_a, proven_b) != (a, b)
        && let Ok(planned) = number_plan(
            decoded,
            layout,
            pc,
            (general, variant, helpers),
            [(dst, dst_hole), (proven_a, a_hole), (proven_b, b_hole)],
        )
    {
        return Some(planned);
    }
    None
}
