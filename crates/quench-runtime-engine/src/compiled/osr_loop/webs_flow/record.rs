use super::*;
use std::collections::BTreeSet;

/// Records the leaves of `pc`'s successors outside the region. A fallthrough exit sees this instruction's
/// completed definition; an exit before its effects sees the incoming web instead.
pub(super) fn record_successor_leaves(
    region: &LoopRegion,
    webs: &mut Webs,
    offset: usize,
    entries: usize,
    pc: u32,
    reads: &mut Vec<Definition>,
) {
    for successor in successors(region, pc)
        .into_iter()
        .filter(|pc| !inside(region, *pc))
    {
        record_leave(region, webs, (offset, entries), (successor, true), reads);
    }
}

/// The entry registers read: those whose web some read reaches.
pub(super) fn set_entry_reads(webs: &mut Webs, entries: usize, reads: &[Definition]) {
    let read_webs: BTreeSet<Definition> = reads
        .iter()
        .map(|definition| webs.find(*definition))
        .collect();
    webs.entry_read = (0..entries)
        .map(|entry| read_webs.contains(&webs.find(entry)))
        .collect();
}
