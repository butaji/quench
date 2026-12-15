//! The placed parts of a link's planned rows, their starts and each part's branch target.

use super::*;

/// The parts of the planned rows in layout order, each with its row's first part (`starts`). A row's own rows run before
/// and after it at its PC: a branch to the PC lands on the first.
pub(super) fn body_parts<'a>(planned: &'a [Planned], starts: &[usize]) -> Vec<Part<'a>> {
    let mut parts = Vec::new();
    for (row, start) in planned.iter().zip(starts) {
        parts.extend(
            row.pre
                .iter()
                .chain(std::iter::once(row))
                .chain(&row.post)
                .map(|part| (part, *start)),
        );
    }
    parts
}

/// The index of each planned row's first part among all parts.
pub(super) fn row_starts(planned: &[Planned]) -> Vec<usize> {
    let mut at = 0;
    planned
        .iter()
        .map(|row| {
            let start = at;
            at += row.pre.len() + 1 + row.post.len();
            start
        })
        .collect()
}

/// A part of a planned row's run, and the index of the run's first part.
pub(super) type Part<'a> = (&'a Planned, usize);

/// The index among the placed rows that `row` branches to, given the planned rows' `starts`: a
/// stop is its leave row, a branch inside the region its row, a branch out of it a leave row,
/// and a part of the row's own run the part.
pub(super) fn branch_target(
    layout: &Layout,
    leaves: &mut Leaves,
    starts: &[usize],
    (row, run): Part,
    parts: usize,
    entry: usize,
) -> Result<Option<usize>, Refusal> {
    let (header, backedge) = (layout.span.header, layout.span.backedge);
    let leave = match (row.stop, row.branch) {
        (Some(stop), _) => stop.leave(),
        (None, Some(Branch::Part(part))) => return Ok(Some(entry + run + part)),
        (None, Some(Branch::Pc(pc))) if (header..=backedge).contains(&pc) => {
            return Ok(Some(entry + starts[(pc - header) as usize]));
        }
        (None, Some(Branch::Pc(pc))) => HoleKind::Pc(pc),
        (None, None) => return Ok(None),
    };
    Ok(Some(entry + parts + leaves.index(layout, leave)?))
}
