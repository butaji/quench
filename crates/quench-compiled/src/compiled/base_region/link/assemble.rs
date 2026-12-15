//! Linking: the linked body, its hole words, exits, and the placement of stubs and the proven entry.

use super::*;

/// A linked body: its code, the table of its resume stubs, the code offset of each PC's first row
/// (for the PCs that have one, ascending), and the symbols its code names.
pub struct Linked {
    pub code: Vec<u8>,
    pub resumes: ResumeTable,
    pub entries: Vec<(u32, usize)>,
    pub symbols: Vec<SymbolSite>,
    /// The parameter registers whose Number guards the proven-arguments entry skips (`u64::MAX`: no such entry).
    pub number_guards: u64,
    /// The code offset of a loop region's proven entry (`region_proven_offset`); `None` for a body.
    pub proven_entry: Option<usize>,
    /// The body's row table for `jit-dump` (`row_map`): empty unless dumping.
    pub rows: String,
    /// The exit census of the body's classified residual (`census::certify_exits`), which its installed code keeps.
    pub certificate: quench_rows::residual::Certificate,
}

/// Lays the entry rows, rows, leave stubs and, for a loop region, resume stubs out as one code buffer
/// behind the entry thunk, with the table of the resume stubs. The hot code is the entry rows and the
/// body, which fall through to their successors; everything a guard, a miss or a branch out of the
/// region reaches (the leave rows, the exit routines and each exiting row's stub) is placed after it
/// (`place_rows`).
/// The hole words of the rows `link` places, in row order: the entry's, the body's, the leave rows' (`leaves` zero words), the
/// stubs', and the proven entry's, which starts at the index returned with them.
pub(super) fn hole_words(
    entry: &[EntryRow],
    body: &[&Planned],
    leaves: usize,
    stubs: &[Stub],
    proven: &Option<Proven>,
) -> (Vec<[u64; HOLES]>, usize) {
    let mut holes: Vec<[u64; HOLES]> = entry.iter().map(|row| row.holes).collect();
    holes.extend(body.iter().map(|row| row.holes));
    holes.extend(std::iter::repeat_n([0; HOLES], leaves));
    holes.extend(stubs.iter().flat_map(Stub::holes));
    let proven_at = holes.len();
    holes.extend(proven.iter().flat_map(Proven::holes));
    (holes, proven_at)
}

/// The exits of the rows `link` places, in row order: the entry's, the body's, the leave rows' (none), the stubs' and the
/// proven entry's (none past its end).
pub(super) fn row_exits(
    entry: &[EntryRow],
    body_exits: Vec<Vec<Target>>,
    leaves: usize,
    stubs: &[Stub],
    proven: &Option<Proven>,
    failed_row: usize,
) -> Vec<Vec<Target>> {
    entry
        .iter()
        .map(|row| row.exits(failed_row))
        .chain(body_exits)
        .chain(std::iter::repeat_with(Vec::new).take(leaves))
        .chain(stubs.iter().flat_map(|stub| stub.exits(failed_row)))
        .chain(std::iter::repeat_with(Vec::new).take(proven.as_ref().map_or(0, Proven::len)))
        .collect()
}

/// Links a region's planned rows: its entry, its body's rows, then its leaves, stubs and proven entry, in that order.
pub fn link(
    layout: &Layout,
    planned: &[Planned],
    labels: &[String],
) -> Result<Linked, Refusal> {
    let starts = row_starts(planned);
    let parts = body_parts(planned, &starts);
    let body: Vec<&Planned> = parts.iter().map(|(part, _)| *part).collect();
    let entry = entry_rows(layout, &layout.webs.entry_live(&layout.span), 0, layout.arguments)?;
    let (g, n) = (entry.len(), body.len());
    let proven = Proven::new(layout, &entry);
    let (mut leaves, failed) = Leaves::open(layout)?;
    let targets = branch_targets(layout, &mut leaves, &starts, &parts, n, g)?;
    let (body_exits, routines, certificate) = certified_exits(layout, (planned, labels), &body, (g, n), &mut leaves)?;
    let stubs = link_stubs(layout, planned, g, &starts)?;
    let (holes, proven_at) = hole_words(&entry, &body, leaves.0.len(), &stubs, &proven);
    let failed_row = g + n + failed;
    let mut rows = placed_rows(&entry, &body, &leaves, &holes, &targets, failed_row);
    let jump = leave_row(jump_row());
    let (jumps, proven_row) = place_stubs_and_proven(
        layout,
        &mut rows,
        (&stubs[..], &jump, &holes[..]),
        &proven,
        (proven_at, failed_row),
    )?;
    place_linked(
        layout,
        (planned, &starts, labels),
        &entry,
        &body,
        (body_exits, routines, certificate),
        leaves.0.len(),
        &stubs,
        &proven,
        &rows,
        &jumps,
        (failed_row, proven_row),
    )
}

/// Places the resume stubs' rows and jumps (`place_stubs`), then the proven entry's rows after them: the stubs' jumps,
/// and the index of the proven entry's first row.
pub(super) fn place_stubs_and_proven<'a>(
    layout: &Layout,
    rows: &mut Vec<Placed<'a>>,
    (stubs, jump, holes): (&'a [Stub], &'a Stencil, &'a [[u64; HOLES]]),
    proven: &Option<Proven>,
    (proven_at, failed_row): (usize, usize),
) -> Result<(Vec<Jump>, usize), Refusal> {
    let jumps = place_stubs(rows, stubs, jump, holes, failed_row);
    // A loop region's proven entry starts at its first row past the shape checks, which lead its entry rows (`entry_rows`).
    let proven_row = match layout.ending {
        Ending::Region => loop_shape_count(layout),
        Ending::Body => rows.len(),
    };
    place_proven(proven, rows, holes, proven_at)?;
    Ok((jumps, proven_row))
}
