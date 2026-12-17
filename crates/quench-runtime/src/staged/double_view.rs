//! Raw-double views of double-backed arrays (`heap::DOUBLE_LEN`): what a loop proves once at its
//! entering edge and reads and writes as a `Float64Array`'s elements (`lane_region::ElementViews::Double`).

use crate::staged::ArenaStage;
use super::elements::{from_values, prove_view};
use crate::staged::element_run_layout::ELEMENT_RUN_OTHERS_OFFSET;
use super::region::Region;

/// The raw doubles of the direct array `base` among the array records at `records`, whose backing
/// is double (`heap::DOUBLE_LEN`) and counts no hole, writable where `writable`: their first word
/// and count. `None` (leaving at `miss`) for any other value or backing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn double_view<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    writable: bool,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let view = prove_view(stage, base, writable, miss)?;
    let flag = view.encoding.double(stage)?;
    let double = stage.ne_imm(flag, 0u32);
    stage.guard(double, miss)?;
    // A double backing's count of others is of its holes (`heap::DOUBLE_LEN`).
    let holes = stage.load_u32(
        Region::Elements.mutable(),
        view.values,
        from_values(ELEMENT_RUN_OTHERS_OFFSET),
    );
    let packed = stage.eq_imm(holes, 0u32);
    stage.guard(packed, miss)?;
    Some((view.values, view.length))
}
