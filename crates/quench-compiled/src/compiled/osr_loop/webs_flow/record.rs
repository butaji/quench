use super::*;

/// Records the leaves of `pc`'s successors outside the region. A fallthrough exit sees this instruction's
/// completed definition; an exit before its effects sees the incoming web instead.
pub(super) fn record_successor_leaves(
    region: &LoopRegion,
    webs: &mut Webs,
    offset: usize,
    entries: usize,
    pc: u32,
) {
    for successor in successors(region, pc)
        .into_iter()
        .filter(|pc| !inside(region, *pc))
    {
        record_leave(region, webs, (offset, entries), (successor, true));
    }
}
