use super::*;
use super::parts::Part;
use crate::compiled::Refusal;
use quench_rows::residual::Certificate;

/// The branch target of each part, in part order (see `branch_target`).
pub(super) fn branch_targets(
    layout: &Layout,
    leaves: &mut Leaves,
    starts: &[usize],
    parts: &[Part],
    n: usize,
    g: usize,
) -> Result<Vec<Option<usize>>, Refusal> {
    parts
        .iter()
        .map(|part| branch_target(layout, leaves, starts, *part, n, g))
        .collect()
}

/// The resume stubs of a loop region; a plain region has none.
pub(super) fn link_stubs(
    layout: &Layout,
    planned: &[Planned],
    g: usize,
    starts: &[usize],
) -> Result<Vec<Stub>, Refusal> {
    if layout.ending == Ending::Region {
        resume_stubs(layout, planned, (g, starts))
    } else {
        Ok(Vec::new())
    }
}

/// Places the proven-arguments entry's rows, when there is one.
pub(super) fn place_proven<'a>(
    proven: &Option<Proven>,
    rows: &mut Vec<Placed<'a>>,
    holes: &'a [[u64; HOLES]],
    proven_at: usize,
) -> Result<(), Refusal> {
    if let Some(proven) = proven {
        proven.place(rows, holes, proven_at)?;
    }
    Ok(())
}

/// Puts the placed rows into code: the exits and symbols that go with them, then `place_rows`; the linked body they make,
/// with the certificate of its exits.
pub(super) fn place_linked(
    layout: &Layout,
    (planned, starts, labels): (&[Planned], &[usize], &[String]),
    entry: &[EntryRow],
    body: &[&Planned],
    (body_exits, routines, certificate): (Vec<Vec<Target>>, Vec<Vec<u8>>, Certificate),
    leaves: usize,
    stubs: &[Stub],
    proven: &Option<Proven>,
    rows: &[Placed],
    jumps: &[Jump],
    (failed_row, proven_row): (usize, usize),
) -> Result<Linked, Refusal> {
    let exits = row_exits(entry, body_exits, leaves, stubs, proven, failed_row);
    debug_assert_eq!(exits.len(), rows.len());
    let mut symbols = vec![NO_SYMBOLS; entry.len()];
    symbols.extend(body.iter().map(|row| row.symbolic));
    symbols.resize(rows.len(), NO_SYMBOLS);
    let (code, offsets, thunk, sites) = place_rows(
        layout.ending,
        rows,
        (&exits, &routines),
        jumps,
        proven_row,
        &symbols,
    )?;
    let g = entry.len();
    Ok(Linked {
        code,
        resumes: ResumeTable::of(thunk, stubs, jumps, &offsets)?,
        entries: linked_entries(layout, planned, starts, &offsets, g),
        symbols: sites,
        number_guards: proven.as_ref().map_or(u64::MAX, |_| guard_mask(entry)),
        proven_entry: region_proven_offset(layout.ending),
        rows: row_map(layout, planned, labels, (&offsets, g), body),
        certificate,
    })
}
