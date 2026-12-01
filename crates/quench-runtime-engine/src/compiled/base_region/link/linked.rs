use super::*;

pub(super) fn linked_entries(
    layout: &Layout,
    planned: &[Planned],
    starts: &[usize],
    offsets: &[usize],
    g: usize,
) -> Vec<(u32, usize)> {
    let pcs = layout.entries.iter().filter(|&&(_, row)| {
        !planned[row as usize].stencil.code.is_empty() || !planned[row as usize].pre.is_empty()
    });
    let entries: Vec<(u32, usize)> = pcs
        .map(|&(pc, row)| (pc, offsets[g + starts[row as usize]]))
        .collect();
    entries
}
